use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Output;

use crate::askpass::{configure_credential, configure_ssh};
use crate::progress::run_streaming;
use crate::write::Failure;
use crate::{CancelFlag, GitCli, HttpsCredential, Progress, Repository, Result};

impl Repository {
    pub(crate) fn transfer<S: AsRef<OsStr>>(
        &self,
        args: &[S],
        credential: Option<&HttpsCredential>,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<()> {
        let dir = self.command_dir();
        let args: Vec<OsString> = args.iter().map(|arg| arg.as_ref().to_os_string()).collect();
        let cancel = self.transfer_cancel();
        let output = run_transfer(self.cli(), &dir, &args, credential, cancel, progress)?;
        if output.status.success() {
            Ok(())
        } else {
            Err(Failure::new(dir, &args, &output).into_error(|_| Vec::new()))
        }
    }
}

pub(crate) fn run_transfer(
    cli: &GitCli,
    dir: &Path,
    args: &[OsString],
    credential: Option<&HttpsCredential>,
    cancel: Option<&CancelFlag>,
    progress: &mut dyn FnMut(Progress),
) -> Result<Output> {
    let mut command = cli.command(dir);
    command.env("GIT_EDITOR", "true");
    configure_credential(&mut command, cli, credential)?;
    configure_ssh(&mut command, cli, dir)?;
    command.args(args);
    run_streaming(command, cancel, progress)
}
