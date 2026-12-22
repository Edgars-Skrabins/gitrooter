use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gitrooter_git::{CancelFlag, GitCli, HttpsCredential, Progress, Repository, SubmoduleFailure};
use gitrooter_github::SecretToken;
use gitrooter_store::{RepositoryEntry, RepositoryRegistry};

use crate::{CloneError, CloneSource, create_destination};

const GITHUB_HOST: &str = "github.com";
const HTTPS_SCHEME: &str = "https://";
const TOKEN_USERNAME: &str = "x-access-token";
const REMOVE_ATTEMPTS: u32 = 50;
const REMOVE_RETRY_DELAY: Duration = Duration::from_millis(100);

#[derive(Debug, Clone)]
pub struct CloneRequest {
    pub source: CloneSource,
    pub destination_root: PathBuf,
    pub token: Option<SecretToken>,
}

#[derive(Debug)]
pub struct ClonedRepository {
    pub entry: RepositoryEntry,
    pub failed_submodules: Vec<SubmoduleFailure>,
}

#[derive(Debug, Clone)]
pub struct CloneService {
    cli: GitCli,
    registry: Arc<Mutex<RepositoryRegistry>>,
}

impl CloneService {
    pub fn new(cli: GitCli, registry: Arc<Mutex<RepositoryRegistry>>) -> Self {
        Self { cli, registry }
    }

    pub fn locate(registry: Arc<Mutex<RepositoryRegistry>>) -> Result<Self, CloneError> {
        let cli = GitCli::locate()?.with_askpass(std::env::current_exe()?);
        Ok(Self::new(cli, registry))
    }

    pub async fn clone_repository(
        &self,
        request: CloneRequest,
        cancel: CancelFlag,
        progress: impl FnMut(Progress) + Send + 'static,
    ) -> Result<ClonedRepository, CloneError> {
        let service = self.clone();
        tokio::task::spawn_blocking(move || service.clone_blocking(request, &cancel, progress))
            .await?
    }

    fn clone_blocking(
        &self,
        request: CloneRequest,
        cancel: &CancelFlag,
        mut progress: impl FnMut(Progress),
    ) -> Result<ClonedRepository, CloneError> {
        let url = request.source.url().to_string();
        let name = request
            .source
            .folder_name()
            .ok_or_else(|| CloneError::InvalidUrl(url.clone()))?;
        let destination = create_destination(&request.destination_root, &name)?;
        let credential = credential_for(&url, request.token.as_ref());
        let cloned = Repository::clone_cancellable(
            self.cli.clone(),
            &url,
            &destination,
            credential.as_ref(),
            cancel,
            &mut progress,
        )
        .and_then(|repository| {
            repository
                .cancelled_by(cancel.clone(), cancel.clone())
                .clone_submodules(credential.as_ref(), &mut progress)
        });
        let failed_submodules = match cloned {
            Ok(failed) => failed,
            Err(error) => {
                remove_partial(&destination);
                return Err(error.into());
            }
        };
        let mut registry = self.registry.lock().unwrap_or_else(PoisonError::into_inner);
        let added = registry.add(&destination, Some(url))?;
        Ok(ClonedRepository {
            entry: added.entry().clone(),
            failed_submodules,
        })
    }
}

pub(crate) fn credential_for(url: &str, token: Option<&SecretToken>) -> Option<HttpsCredential> {
    let token = token?;
    is_github_https(url).then(|| HttpsCredential::new(TOKEN_USERNAME, token.expose(), GITHUB_HOST))
}

fn is_github_https(url: &str) -> bool {
    let url = url.trim();
    let Some(rest) = url
        .get(..HTTPS_SCHEME.len())
        .filter(|scheme| scheme.eq_ignore_ascii_case(HTTPS_SCHEME))
        .map(|_| &url[HTTPS_SCHEME.len()..])
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    host.eq_ignore_ascii_case(GITHUB_HOST)
}

fn remove_partial(path: &Path) {
    for _ in 0..REMOVE_ATTEMPTS {
        match std::fs::remove_dir_all(path) {
            Ok(()) => return,
            Err(error) if error.kind() == ErrorKind::NotFound => return,
            Err(_) => std::thread::sleep(REMOVE_RETRY_DELAY),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn token() -> SecretToken {
        SecretToken::new("gho_secret".to_string())
    }

    #[test]
    fn github_https_urls_are_recognised() {
        for url in [
            "https://github.com/octocat/hello.git",
            "HTTPS://GitHub.com/octocat/hello",
            "https://octocat@github.com/octocat/hello.git",
            "https://github.com:443/octocat/hello.git",
            "  https://github.com/octocat/hello.git ",
        ] {
            assert!(is_github_https(url), "{url}");
        }
    }

    #[test]
    fn other_urls_are_not_github_https() {
        for url in [
            "http://github.com/octocat/hello.git",
            "git@github.com:octocat/hello.git",
            "ssh://git@github.com/octocat/hello.git",
            "https://gitlab.com/octocat/hello.git",
            "https://github.com.evil.example/octocat/hello.git",
            "https://evil.example/github.com/hello.git",
            "file:///C:/repos/github.com",
            "https:",
            "",
        ] {
            assert!(!is_github_https(url), "{url}");
        }
    }

    #[test]
    fn token_is_supplied_only_for_github_https() {
        let credential = credential_for("https://github.com/o/r.git", Some(&token())).unwrap();
        assert_eq!(credential.username(), TOKEN_USERNAME);
        assert_eq!(credential.token(), "gho_secret");
        assert_eq!(credential.host(), GITHUB_HOST);
        assert_eq!(credential_for("https://github.com/o/r.git", None), None);
        assert_eq!(
            credential_for("git@github.com:o/r.git", Some(&token())),
            None
        );
        assert_eq!(
            credential_for("https://example.com/o/r.git", Some(&token())),
            None
        );
    }

    #[test]
    fn remove_partial_deletes_read_only_files() {
        let dir = TempDir::new().unwrap();
        let partial = dir.path().join("partial");
        let pack = partial.join(".git").join("objects").join("pack");
        fs::create_dir_all(&pack).unwrap();
        let file = pack.join("pack-1.pack");
        fs::write(&file, "data").unwrap();
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();
        remove_partial(&partial);
        assert!(!partial.exists());
        assert!(dir.path().exists());
    }
}
