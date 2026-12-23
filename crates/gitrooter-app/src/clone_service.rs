use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gitrooter_git::{
    CancelFlag, GitCli, Progress, Repository, SubmoduleFailure, without_credentials,
};
use gitrooter_store::{RepositoryEntry, RepositoryRegistry};

use crate::accounts::RemoteAccess;
use crate::{CloneError, CloneSource, create_destination};

const REMOVE_ATTEMPTS: u32 = 50;
const REMOVE_RETRY_DELAY: Duration = Duration::from_millis(100);

#[derive(Debug, Clone)]
pub struct CloneRequest {
    pub source: CloneSource,
    pub destination_root: PathBuf,
    pub access: RemoteAccess,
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
            .ok_or_else(|| CloneError::InvalidUrl(without_credentials(&url)))?;
        let destination = create_destination(&request.destination_root, &name)?;
        let credential = request.access.credential_for(&url);
        let cli = self
            .cli
            .clone()
            .with_ssh_key(request.access.key_for([url.as_str()]));
        let cloned = Repository::clone_cancellable(
            cli,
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
        let added = registry.add(&destination)?;
        Ok(ClonedRepository {
            entry: added.entry().clone(),
            failed_submodules,
        })
    }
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
