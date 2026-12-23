use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::anyhow;
use gitrooter_git::{CancelFlag, GitCli, HttpsCredential, check_ssh_key};
use gitrooter_github::{Error, GitHubAuth, GitHubClient, Result, SecretToken};
use gitrooter_store::{AccountAccess, AccountEntry, AccountList};
use uuid::Uuid;

use crate::GitHubReadiness;
use crate::github_address::{Protocol, protocol_of};

const GITHUB_HOST: &str = "github.com";
const HTTPS_SCHEME: &str = "https://";
const TOKEN_USERNAME: &str = "x-access-token";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteAccess {
    pub token_account: Option<u64>,
    pub ssh_key: Option<PathBuf>,
}

impl RemoteAccess {
    pub fn credential_for(&self, url: &str) -> Option<HttpsCredential> {
        let account = self.token_account?;
        is_github_https(url).then(|| {
            HttpsCredential::new(TOKEN_USERNAME, GITHUB_HOST).for_account(account.to_string())
        })
    }

    pub fn key_for<'a>(&self, urls: impl IntoIterator<Item = &'a str>) -> Option<PathBuf> {
        let mut to_github = false;
        for url in urls {
            match protocol_of(url) {
                Some(Protocol::Ssh) => to_github = true,
                None if is_ssh(url) => return None,
                _ => {}
            }
        }
        self.ssh_key.clone().filter(|_| to_github)
    }
}

pub struct Accounts {
    github: GitHubAuth,
    list: Mutex<AccountList>,
}

impl Accounts {
    pub fn new(github: GitHubAuth, list: AccountList) -> Accounts {
        let accounts = Accounts {
            github,
            list: Mutex::new(list),
        };
        if let Err(error) = accounts.keep_former_account() {
            tracing::warn!(%error, "could not take over the account that was signed in");
        }
        accounts
    }

    pub fn github(&self) -> &GitHubAuth {
        &self.github
    }

    pub fn list(&self) -> Vec<AccountEntry> {
        self.lock().list().to_vec()
    }

    pub fn get(&self, id: Uuid) -> Option<AccountEntry> {
        self.lock().get(id).cloned()
    }

    pub fn default_account(&self) -> Option<AccountEntry> {
        self.lock().default_account().cloned()
    }

    fn preferred(&self, chosen: Option<Uuid>) -> Option<AccountEntry> {
        let list = self.lock();
        chosen
            .and_then(|id| list.get(id))
            .or_else(|| list.default_account())
            .cloned()
    }

    pub fn token_account(&self, chosen: Option<Uuid>) -> Option<AccountEntry> {
        self.preferred(chosen)
            .into_iter()
            .chain(self.default_account())
            .chain(self.list())
            .find(|entry| entry.github_id().is_some())
    }

    pub fn readiness(&self, chosen: Option<Uuid>) -> GitHubReadiness {
        match self.token_account(chosen) {
            Some(account) if account.refused => GitHubReadiness::Refused,
            Some(_) => GitHubReadiness::Ready,
            None if self.lock().list().is_empty() => GitHubReadiness::NoAccount,
            None => GitHubReadiness::OnlySsh,
        }
    }

    pub fn remote_access(&self, chosen: Option<Uuid>) -> RemoteAccess {
        RemoteAccess {
            token_account: self
                .token_account(chosen)
                .filter(|account| !account.refused)
                .and_then(|account| account.github_id()),
            ssh_key: self
                .preferred(chosen)
                .and_then(|account| account.ssh_key().cloned()),
        }
    }

    pub fn token_problem(&self) -> Option<String> {
        let github_id = self.remote_access(None).token_account?;
        self.github
            .token(github_id)
            .err()
            .map(|error| error.to_string())
    }

    pub async fn ask<T, F>(
        &self,
        chosen: Option<Uuid>,
        work: impl FnOnce(GitHubClient) -> F,
    ) -> Result<T>
    where
        F: Future<Output = Result<T>>,
    {
        let account = self
            .token_account(chosen)
            .filter(|account| !account.refused)
            .ok_or(Error::Unauthorized)?;
        let github_id = account.github_id().ok_or(Error::Unauthorized)?;
        let result = match self.github.client(github_id) {
            Ok(client) => work(client).await,
            Err(error) => Err(error),
        };
        if matches!(result, Err(Error::Unauthorized)) {
            self.set_refused(account.id, true);
        }
        result
    }

    pub async fn check(&self) {
        for account in self.list() {
            let Some(github_id) = account.github_id() else {
                continue;
            };
            match self.github.account(github_id).await {
                Ok(found) => self.change(account.id, |entry| {
                    entry.login = found.login;
                    entry.name = found.display_name.unwrap_or_default();
                    entry.refused = false;
                }),
                Err(Error::Unauthorized) => self.set_refused(account.id, true),
                Err(error) => {
                    tracing::warn!(%error, "could not check the GitHub account");
                }
            }
        }
    }

    pub async fn add_token(&self, token: SecretToken) -> anyhow::Result<AccountEntry> {
        let account = self.github.sign_in(token).await?;
        self.add(AccountEntry::new(
            &account.login,
            account.display_name.as_deref().unwrap_or_default(),
            AccountAccess::Token {
                github_id: account.id,
            },
        ))
    }

    pub fn add_ssh_key(
        &self,
        git: &GitCli,
        key: &Path,
        cancel: &CancelFlag,
    ) -> anyhow::Result<AccountEntry> {
        if !key.is_file() {
            return Err(anyhow!("{} is not a file.", key.display()));
        }
        let login = check_ssh_key(git, key, GITHUB_HOST, cancel)?;
        self.add(AccountEntry::new(
            &login,
            "",
            AccountAccess::Ssh {
                key: key.to_path_buf(),
            },
        ))
    }

    pub fn set_default(&self, id: Uuid) -> anyhow::Result<()> {
        Ok(self.lock().set_default(id)?)
    }

    pub fn remove(&self, id: Uuid) -> anyhow::Result<()> {
        let github_id = self.lock().get(id).and_then(AccountEntry::github_id);
        if let Some(github_id) = github_id {
            self.github.sign_out(github_id)?;
        }
        self.lock().remove(id)?;
        Ok(())
    }

    fn add(&self, entry: AccountEntry) -> anyhow::Result<AccountEntry> {
        let mut list = self.lock();
        let id = list.add(entry.clone())?;
        Ok(list.get(id).cloned().unwrap_or(entry))
    }

    fn keep_former_account(&self) -> anyhow::Result<()> {
        let mut list = self.lock();
        if list.is_saved() {
            return Ok(());
        }
        let Some(github_id) = self.github.former_account()? else {
            return Ok(());
        };
        if self.github.token(github_id)?.is_some() {
            list.add(AccountEntry::new(
                "",
                "",
                AccountAccess::Token { github_id },
            ))?;
        }
        Ok(())
    }

    fn set_refused(&self, id: Uuid, refused: bool) {
        self.change(id, |entry| entry.refused = refused);
    }

    fn change(&self, id: Uuid, change: impl FnOnce(&mut AccountEntry)) {
        if let Err(error) = self.lock().update_entry(id, change) {
            tracing::warn!(%error, "could not update the account");
        }
    }

    fn lock(&self) -> MutexGuard<'_, AccountList> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }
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

fn is_ssh(url: &str) -> bool {
    let url = url.trim();
    if let Some((scheme, _)) = url.split_once("://") {
        return scheme.to_ascii_lowercase().contains("ssh");
    }
    let host = url.split('/').next().unwrap_or_default();
    host.split_once(':').is_some_and(|(host, _)| host.len() > 1)
}

#[cfg(test)]
pub(crate) fn load_without_accounts(
    paths: gitrooter_store::StorePaths,
    runtime: tokio::runtime::Handle,
) -> anyhow::Result<std::rc::Rc<crate::AppContext>> {
    let github = GitHubAuth::new(
        gitrooter_github::GitHubConfig::default(),
        Box::new(tests::NoTokens),
    );
    crate::AppContext::load_with_github(paths, runtime, github)
}

#[cfg(test)]
mod tests {
    use gitrooter_github::TokenStore;

    use super::*;

    pub struct NoTokens;

    impl TokenStore for NoTokens {
        fn save(&self, _account_id: u64, _token: &SecretToken) -> Result<()> {
            Ok(())
        }

        fn load(&self, _account_id: u64) -> Result<Option<SecretToken>> {
            Ok(None)
        }

        fn delete(&self, _account_id: u64) -> Result<()> {
            Ok(())
        }

        fn former_account(&self) -> Result<Option<u64>> {
            Ok(None)
        }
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
    fn credentials_are_supplied_only_for_github_https() {
        let access = RemoteAccess {
            token_account: Some(7),
            ssh_key: None,
        };
        let credential = access.credential_for("https://github.com/o/r.git").unwrap();
        assert_eq!(credential.username(), TOKEN_USERNAME);
        assert_eq!(credential.host(), GITHUB_HOST);
        assert_eq!(access.credential_for("git@github.com:o/r.git"), None);
        assert_eq!(access.credential_for("https://example.com/o/r.git"), None);
        let none = RemoteAccess::default();
        assert_eq!(none.credential_for("https://github.com/o/r.git"), None);
    }

    #[test]
    fn keys_are_used_only_when_every_ssh_remote_is_on_github() {
        let key = PathBuf::from("id_work");
        let access = RemoteAccess {
            token_account: None,
            ssh_key: Some(key.clone()),
        };
        let github = "git@github.com:o/r.git";
        for other in [
            "https://example.com/o/r.git",
            "https://github.com/o/r.git",
            "D:\\mirror\\r.git",
            "D:/mirror/r.git",
            "../r.git",
            "file:///srv/r.git",
        ] {
            assert_eq!(
                access.key_for([github, other]),
                Some(key.clone()),
                "{other}"
            );
            assert_eq!(access.key_for([other]), None, "{other}");
        }
        for other in ["git@example.com:o/r.git", "ssh://example.com/r", "work:o/r"] {
            assert_eq!(access.key_for([github, other]), None, "{other}");
        }
        assert_eq!(RemoteAccess::default().key_for([github]), None);
    }
}
