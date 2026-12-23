use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::ahead_behind::AheadBehindCounts;
use crate::askpass::SSH_ASKPASS_REQUIRE;
use crate::{CancelFlag, Error, GitCli, Result};

const NO_PROMPTS: [(&str, &str); 4] = [
    ("GCM_INTERACTIVE", "never"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_ASKPASS", ""),
    (SSH_ASKPASS_REQUIRE, "never"),
];

#[derive(Clone)]
pub struct Repository {
    inner: gix::ThreadSafeRepository,
    cli: GitCli,
    cancel: Option<CancelFlag>,
    transfer_cancel: Option<CancelFlag>,
    ahead_behind: AheadBehindCounts,
}

impl Repository {
    pub fn open(path: &Path) -> Result<Repository> {
        Repository::open_with_cli(path, GitCli::locate()?)
    }

    pub fn open_with_cli(path: &Path, cli: GitCli) -> Result<Repository> {
        let absolute = std::path::absolute(path)?;
        let inner = gix::ThreadSafeRepository::discover(&absolute)
            .map_err(|_| Error::NotARepository { path: absolute })?;
        Ok(Repository {
            inner,
            cli,
            cancel: None,
            transfer_cancel: None,
            ahead_behind: AheadBehindCounts::default(),
        })
    }

    pub fn cancelled_by(&self, commands: CancelFlag, transfers: CancelFlag) -> Repository {
        Repository {
            cancel: Some(commands),
            transfer_cancel: Some(transfers),
            ..self.clone()
        }
    }

    pub fn uncancellable(&self) -> Repository {
        Repository {
            cancel: None,
            transfer_cancel: None,
            ..self.clone()
        }
    }

    pub fn with_ssh_key(&self, key: Option<PathBuf>) -> Repository {
        Repository {
            cli: self.cli.clone().with_ssh_key(key),
            ..self.clone()
        }
    }

    pub fn without_prompts(&self) -> Repository {
        let cli = NO_PROMPTS
            .iter()
            .fold(self.cli.clone(), |cli, (key, value)| {
                cli.with_env(*key, *value)
            });
        Repository {
            cli,
            ..self.clone()
        }
    }

    pub(crate) fn sharing_counts_of(mut self, other: &Repository) -> Repository {
        self.ahead_behind = other.ahead_behind.clone();
        self
    }

    pub(crate) fn ahead_behind(&self) -> &AheadBehindCounts {
        &self.ahead_behind
    }

    pub(crate) fn cancel(&self) -> Option<&CancelFlag> {
        self.cancel.as_ref()
    }

    pub(crate) fn transfer_cancel(&self) -> Option<&CancelFlag> {
        self.transfer_cancel.as_ref()
    }

    pub fn cli(&self) -> &GitCli {
        &self.cli
    }

    pub(crate) fn gix(&self) -> gix::Repository {
        self.inner.to_thread_local()
    }

    pub(crate) fn fresh_gix(&self) -> Result<gix::Repository> {
        Ok(gix::open(self.gix().git_dir())?)
    }

    pub(crate) fn work_dir(&self) -> Result<PathBuf> {
        self.inner
            .work_dir()
            .map(Path::to_path_buf)
            .ok_or(Error::NoWorkingTree)
    }

    pub(crate) fn run_git<I, S>(&self, args: I) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let dir = self
            .inner
            .work_dir()
            .unwrap_or_else(|| self.inner.git_dir());
        self.cli.run(dir, args)
    }
}
