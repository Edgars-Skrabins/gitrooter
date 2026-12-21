use std::ffi::OsString;
use std::path::Path;

use crate::network::run_transfer;
use crate::write::Failure;
use crate::{CancelFlag, Error, GitCli, HttpsCredential, Progress, Repository, Result};

const FALLBACK_BRANCH: &str = "main";

impl Repository {
    pub fn clone(
        url: &str,
        dest: &Path,
        credential: Option<&HttpsCredential>,
        progress: impl FnMut(Progress),
    ) -> Result<Repository> {
        Repository::clone_with_cli(GitCli::locate()?, url, dest, credential, progress)
    }

    pub fn clone_with_cli(
        cli: GitCli,
        url: &str,
        dest: &Path,
        credential: Option<&HttpsCredential>,
        progress: impl FnMut(Progress),
    ) -> Result<Repository> {
        clone_into(cli, url, dest, credential, None, progress)
    }

    pub fn clone_cancellable(
        cli: GitCli,
        url: &str,
        dest: &Path,
        credential: Option<&HttpsCredential>,
        cancel: &CancelFlag,
        progress: impl FnMut(Progress),
    ) -> Result<Repository> {
        clone_into(cli, url, dest, credential, Some(cancel), progress)
    }

    pub fn init(path: &Path) -> Result<Repository> {
        Repository::init_with_cli(path, GitCli::locate()?)
    }

    pub fn init_with_cli(path: &Path, cli: GitCli) -> Result<Repository> {
        let path = std::path::absolute(path)?;
        std::fs::create_dir_all(&path)?;
        let branch = match cli.config_value(&path, "init.defaultBranch")? {
            Some(branch) => branch,
            None => FALLBACK_BRANCH.to_owned(),
        };
        cli.run(&path, ["init", "-q", "-b", &branch])?;
        Repository::open_with_cli(&path, cli)
    }
}

fn clone_into(
    cli: GitCli,
    url: &str,
    dest: &Path,
    credential: Option<&HttpsCredential>,
    cancel: Option<&CancelFlag>,
    mut progress: impl FnMut(Progress),
) -> Result<Repository> {
    let dest = std::path::absolute(dest)?;
    let parent = dest.parent().unwrap_or(&dest).to_path_buf();
    std::fs::create_dir_all(&parent)?;
    let args: Vec<OsString> = vec![
        "clone".into(),
        "--progress".into(),
        "--".into(),
        url.into(),
        dest.clone().into_os_string(),
    ];
    let output = run_transfer(&cli, &parent, &args, credential, cancel, &mut progress)?;
    if cancel.is_some_and(CancelFlag::is_cancelled) {
        return Err(Error::Cancelled);
    }
    if !output.status.success() {
        return Err(Failure::new(parent, &args, &output).into_error(|_| Vec::new()));
    }
    Repository::open_with_cli(&dest, cli)
}
