use std::sync::atomic::{AtomicU64, Ordering};

use crate::ref_names::{BRANCH_PREFIX, REMOTE_PREFIX};
use crate::text::lossy;
use crate::{CommitId, Error, HttpsCredential, Progress, Repository, Result};

const FETCHED_PREFIX: &str = "refs/gitrooter/fetched-";
const PULL_FAST_FORWARD: &str = "pull.ff";
const FAST_FORWARD_ONLY: &[u8] = b"only";

static FETCHES: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    pub local: CommitId,
    pub remote: Option<CommitId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForcePush {
    pub lease: Lease,
    pub dropped: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PushOptions {
    pub set_upstream: bool,
    pub force: Option<Lease>,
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
            self.uncancellable()
                .write_git(["update-ref", "-d", &fetched_ref])?;
        }
        transferred?;
        commit.ok_or_else(|| Error::UnexpectedOutput {
            message: format!("{branch} was not fetched from {remote}"),
        })
    }

    pub fn fetch_commits(
        &self,
        remote: &str,
        commits: &[CommitId],
        credential: Option<&HttpsCredential>,
        mut progress: impl FnMut(Progress),
    ) -> Result<()> {
        let missing = self.missing_commits(commits)?;
        if missing.is_empty() {
            return Ok(());
        }
        let mut args = vec![
            "fetch",
            "--progress",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            "--",
            remote,
        ];
        args.extend(missing.iter().map(|commit| commit.as_str()));
        self.transfer(&args, credential, &mut progress)
    }

    pub fn has_commits(&self, commits: &[CommitId]) -> Result<bool> {
        Ok(self.missing_commits(commits)?.is_empty())
    }

    fn missing_commits<'a>(&self, commits: &'a [CommitId]) -> Result<Vec<&'a CommitId>> {
        let repo = self.fresh_gix()?;
        let mut missing = Vec::new();
        for commit in commits {
            if !repo.has_object(commit.to_object_id()?) {
                missing.push(commit);
            }
        }
        Ok(missing)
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
        self.check_identity_for_rebase(commit.as_str())?;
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
        credential: Option<&HttpsCredential>,
        progress: impl FnMut(Progress),
    ) -> Result<()> {
        let options = PushOptions {
            set_upstream,
            ..PushOptions::default()
        };
        self.push_with(remote, branch, options, credential, progress)
    }

    pub fn force_push(&self, remote: &str, branch: &str) -> Result<ForcePush> {
        let branch = self.check_ref_name(BRANCH_PREFIX, branch)?;
        let local = self
            .ref_target(&format!("{BRANCH_PREFIX}{branch}"))?
            .ok_or_else(|| Error::InvalidRevision {
                revision: branch.to_owned(),
            })?;
        let remote = self.ref_target(&format!("{REMOTE_PREFIX}{remote}/{branch}"))?;
        let dropped = match &remote {
            Some(remote) => self.count_missing(remote, &local)?,
            None => 0,
        };
        Ok(ForcePush {
            lease: Lease { local, remote },
            dropped,
        })
    }

    fn count_missing(&self, commit: &CommitId, from: &CommitId) -> Result<usize> {
        let excluded = format!("^{from}");
        let output = self.write_git(["rev-list", "--count", commit.as_str(), &excluded])?;
        let text = lossy(&output);
        text.trim().parse().map_err(|_| Error::UnexpectedOutput {
            message: text.trim().to_owned(),
        })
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
        if let Some(lease) = &options.force {
            self.expect_ref(&format!("{BRANCH_PREFIX}{branch}"), Some(&lease.local))?;
            self.expect_ref(
                &format!("{REMOTE_PREFIX}{remote}/{branch}"),
                lease.remote.as_ref(),
            )?;
            args.push(lease_option(branch, lease.remote.as_ref()));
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

pub(crate) fn lease_option(branch: &str, expected: Option<&CommitId>) -> String {
    let expected = expected.map(CommitId::as_str).unwrap_or_default();
    format!("--force-with-lease={BRANCH_PREFIX}{branch}:{expected}")
}
