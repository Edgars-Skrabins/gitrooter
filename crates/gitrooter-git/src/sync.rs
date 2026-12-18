use crate::ref_names::BRANCH_PREFIX;
use crate::{HttpsCredential, Progress, Repository, Result};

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

    pub fn pull(
        &self,
        rebase: bool,
        credential: Option<&HttpsCredential>,
        mut progress: impl FnMut(Progress),
    ) -> Result<()> {
        let args = ["pull", "--progress", rebase_option(rebase)];
        self.transfer(&args, credential, &mut progress)
    }

    pub fn pull_branch(
        &self,
        remote: &str,
        branch: &str,
        rebase: bool,
        credential: Option<&HttpsCredential>,
        mut progress: impl FnMut(Progress),
    ) -> Result<()> {
        let branch = self.check_ref_name(BRANCH_PREFIX, branch)?;
        let refspec = format!("{BRANCH_PREFIX}{branch}");
        let args = [
            "pull",
            "--progress",
            rebase_option(rebase),
            "--",
            remote,
            &refspec,
        ];
        self.transfer(&args, credential, &mut progress)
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

fn rebase_option(rebase: bool) -> &'static str {
    if rebase { "--rebase" } else { "--no-rebase" }
}
