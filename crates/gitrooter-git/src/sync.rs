use std::sync::atomic::{AtomicU64, Ordering};

use crate::ref_names::{BRANCH_PREFIX, REMOTE_PREFIX};
use crate::text::lossy;
use crate::{CommitId, Error, HttpsCredential, Progress, Repository, Result};

const FETCHED_PREFIX: &str = "refs/gitrooter/fetched-";
const PULL_FAST_FORWARD: &str = "pull.ff";
const FAST_FORWARD_ONLY: &[u8] = b"only";

static FETCHES: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PushOptions {
    pub set_upstream: bool,
    pub force_with_lease: bool,
    pub tags: bool,
}

impl Repository {
    pub fn fetch(
        &self,
        remote: Option<&str>,
        prune: bool,
        credential: Option<&HttpsCredential>,
        mut progress: impl FnMut(Progress),
    ) -> Result<()> {
        let mut args = vec!["fetch", "--progress"];
        if prune {
            args.push("--prune");
        }
        match remote {
            Some(remote) => args.extend(["--", remote]),
            None => args.push("--all"),
        }
        self.transfer(&args, credential, &mut progress)
    }

    pub fn fetch_branch(
        &self,
        remote: &str,
        branch: &str,
        credential: Option<&HttpsCredential>,
        mut progress: impl FnMut(Progress),
    ) -> Result<CommitId> {
        let branch = self.check_ref_name(BRANCH_PREFIX, branch)?;
        let number = FETCHES.fetch_add(1, Ordering::Relaxed);
        let fetched_ref = format!("{FETCHED_PREFIX}{}-{number}", std::process::id());
        let refspec = format!("+{BRANCH_PREFIX}{branch}:{fetched_ref}");
        let args = ["fetch", "--progress", "--", remote, &refspec];
        let transferred = self.transfer(&args, credential, &mut progress);
        let commit = self.ref_target(&fetched_ref)?;
        if commit.is_some() {
            self.write_git(["update-ref", "-d", &fetched_ref])?;
        }
        transferred?;
        commit.ok_or_else(|| Error::UnexpectedOutput {
            message: format!("{branch} was not fetched from {remote}"),
        })
    }

    pub fn integrate_fetched(
        &self,
        remote: &str,
        branch: &str,
        commit: &CommitId,
        rebase: bool,
    ) -> Result<()> {
        if rebase && self.head_state()?.commit.is_some() {
            return self.rebase_onto_fetched(remote, branch, commit);
        }
        let name = format!("{remote}/{branch}");
        let message =
            self.default_merge_message(commit.as_str(), "remote-tracking branch", &name)?;
        let mut args = vec!["merge", "--no-edit"];
        args.extend(self.pull_fast_forward()?);
        if let Some(message) = &message {
            args.extend(["-m", message]);
        }
        args.extend(["--end-of-options", commit.as_str()]);
        self.write_git(args)?;
        Ok(())
    }

    fn rebase_onto_fetched(&self, remote: &str, branch: &str, commit: &CommitId) -> Result<()> {
        let tracking = format!("{REMOTE_PREFIX}{remote}/{branch}");
        let output = self.cli().output(
            &self.command_dir(),
            ["merge-base", "--fork-point", &tracking, "HEAD"],
        )?;
        let fork_point = lossy(&output.stdout).trim().to_owned();
        let rewritten = !fork_point.is_empty() && !self.is_merged(&fork_point, commit.as_str())?;
        if rewritten {
            self.write_git(["rebase", "--onto", commit.as_str(), &fork_point])?;
        } else {
            self.write_git(["rebase", "--end-of-options", commit.as_str()])?;
        }
        Ok(())
    }

    fn pull_fast_forward(&self) -> Result<Option<&'static str>> {
        let repo = self.fresh_gix()?;
        let config = repo.config_snapshot();
        if config
            .string(PULL_FAST_FORWARD)
            .is_some_and(|value| value.as_slice() == FAST_FORWARD_ONLY)
        {
            return Ok(Some("--ff-only"));
        }
        Ok(config
            .boolean(PULL_FAST_FORWARD)
            .map(|allowed| if allowed { "--ff" } else { "--no-ff" }))
    }

    pub fn push(
        &self,
        remote: &str,
        branch: &str,
        set_upstream: bool,
        force_with_lease: bool,
        credential: Option<&HttpsCredential>,
        progress: impl FnMut(Progress),
    ) -> Result<()> {
        let options = PushOptions {
            set_upstream,
            force_with_lease,
            tags: false,
        };
        self.push_with(remote, branch, options, credential, progress)
    }

    pub fn push_with(
        &self,
        remote: &str,
        branch: &str,
        options: PushOptions,
        credential: Option<&HttpsCredential>,
        mut progress: impl FnMut(Progress),
    ) -> Result<()> {
        let branch = self.check_ref_name(BRANCH_PREFIX, branch)?;
        let mut args = vec!["push".to_owned(), "--progress".to_owned()];
        if options.set_upstream {
            args.push("--set-upstream".to_owned());
        }
        if options.force_with_lease {
            args.push("--force-with-lease".to_owned());
        }
        if options.tags {
            args.push("--tags".to_owned());
        }
        args.push("--".to_owned());
        args.push(remote.to_owned());
        args.push(format!("{BRANCH_PREFIX}{branch}:{BRANCH_PREFIX}{branch}"));
        self.transfer(&args, credential, &mut progress)
    }
}
