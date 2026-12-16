use crate::ref_names::BRANCH_PREFIX;
use crate::{HttpsCredential, Progress, Repository, Result};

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
        let args = if rebase {
            ["pull", "--progress", "--rebase"]
        } else {
            ["pull", "--progress", "--no-rebase"]
        };
        self.transfer(&args, credential, &mut progress)
    }

    pub fn push(
        &self,
        remote: &str,
        branch: &str,
        set_upstream: bool,
        force_with_lease: bool,
        credential: Option<&HttpsCredential>,
        mut progress: impl FnMut(Progress),
    ) -> Result<()> {
        let branch = self.check_ref_name(BRANCH_PREFIX, branch)?;
        let mut args = vec!["push".to_owned(), "--progress".to_owned()];
        if set_upstream {
            args.push("--set-upstream".to_owned());
        }
        if force_with_lease {
            args.push("--force-with-lease".to_owned());
        }
        args.push("--".to_owned());
        args.push(remote.to_owned());
        args.push(format!("{BRANCH_PREFIX}{branch}:{BRANCH_PREFIX}{branch}"));
        self.transfer(&args, credential, &mut progress)
    }
}
