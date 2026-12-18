use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::{Error, GitCli, Result};

pub struct Repository {
    inner: gix::ThreadSafeRepository,
    cli: GitCli,
}

impl Repository {
    pub fn open(path: &Path) -> Result<Repository> {
        Repository::open_with_cli(path, GitCli::locate()?)
    }

    pub fn open_with_cli(path: &Path, cli: GitCli) -> Result<Repository> {
        let absolute = std::path::absolute(path)?;
        let inner = gix::ThreadSafeRepository::discover(&absolute)
            .map_err(|_| Error::NotARepository { path: absolute })?;
        Ok(Repository { inner, cli })
    }

    pub fn cli(&self) -> &GitCli {
        &self.cli
    }

    pub(crate) fn gix(&self) -> gix::Repository {
        self.inner.to_thread_local()
    }

    pub(crate) fn fresh_gix(&self) -> Result<gix::Repository> {
        let mut repo = self.gix();
        repo.reload()?;
        Ok(repo)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_and_sync<T: Send + Sync>() {}

    #[test]
    fn can_be_shared_between_threads() {
        assert_send_and_sync::<Repository>();
    }
}
