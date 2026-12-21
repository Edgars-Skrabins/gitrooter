use crate::ref_names::{BRANCH_PREFIX, check_revision};
use crate::sync::lease_option;
use crate::text::lossy;
use crate::{CommitId, Error, HttpsCredential, Repository, Result, Stash};

const NO_SECTION: &str = "no such section";
const AUTOSTASH: &str = "autostash";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Switched {
    pub conflicts: Vec<String>,
    pub autostash: Option<Stash>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LocalChanges {
    #[default]
    Keep,
    Merge,
    Discard,
}

impl LocalChanges {
    fn option(self) -> Option<&'static str> {
        match self {
            LocalChanges::Keep => None,
            LocalChanges::Merge => Some("--merge"),
            LocalChanges::Discard => Some("--discard-changes"),
        }
    }
}

impl Repository {
    pub fn create_branch(
        &self,
        name: &str,
        start_point: Option<&str>,
        checkout: bool,
    ) -> Result<()> {
        if checkout {
            self.switch_new_branch(name, start_point, false, LocalChanges::Keep)?;
            return Ok(());
        }
        let name = self.check_new_branch_name(name)?;
        let start_point = start_point.map(check_revision).transpose()?;
        let mut args = vec!["branch", "--end-of-options", name];
        args.extend(start_point);
        self.write_git(args)?;
        Ok(())
    }

    pub fn checkout_branch(&self, name: &str) -> Result<()> {
        self.switch_branch(name, LocalChanges::Keep).map(|_| ())
    }

    pub fn checkout_commit(&self, commit: &CommitId) -> Result<()> {
        self.switch_detached(commit, LocalChanges::Keep).map(|_| ())
    }

    pub fn checkout_remote_branch(&self, remote_branch: &str, local_name: &str) -> Result<()> {
        self.switch_new_branch(local_name, Some(remote_branch), true, LocalChanges::Keep)
            .map(|_| ())
    }

    pub fn switch_branch(&self, name: &str, changes: LocalChanges) -> Result<Switched> {
        let name = check_revision(name)?;
        let mut args = vec!["switch", "-q"];
        args.extend(changes.option());
        args.extend(["--end-of-options", name]);
        self.switch(args, changes)
    }

    pub fn switch_detached(&self, commit: &CommitId, changes: LocalChanges) -> Result<Switched> {
        let mut args = vec!["switch", "-q", "--detach"];
        args.extend(changes.option());
        args.extend(["--end-of-options", commit.as_str()]);
        self.switch(args, changes)
    }

    fn switch(&self, args: Vec<&str>, changes: LocalChanges) -> Result<Switched> {
        if changes != LocalChanges::Merge {
            self.write_git(args)?;
            return Ok(Switched::default());
        }
        let before = self.stashes()?;
        self.write_git(args)?;
        let conflicts = self.unmerged_paths().unwrap_or_default();
        let autostash = self
            .stashes()
            .unwrap_or_default()
            .into_iter()
            .find(|stash| {
                stash.message.starts_with(AUTOSTASH)
                    && !before.iter().any(|earlier| earlier.id == stash.id)
            });
        Ok(Switched {
            conflicts,
            autostash,
        })
    }

    pub fn switch_new_branch(
        &self,
        name: &str,
        start_point: Option<&str>,
        track: bool,
        changes: LocalChanges,
    ) -> Result<Switched> {
        let name = self.check_new_branch_name(name)?;
        let start_point = start_point.map(check_revision).transpose()?;
        let mut args = vec!["switch", "-q", "-c", name];
        if track {
            args.push("--track");
        }
        args.extend(changes.option());
        args.push("--end-of-options");
        args.extend(start_point);
        self.switch(args, changes)
    }

    pub fn is_merged(&self, branch: &str, into: &str) -> Result<bool> {
        let branch = check_revision(branch)?;
        let into = check_revision(into)?;
        let output = self.cli().output(
            &self.command_dir(),
            [
                "merge-base",
                "--is-ancestor",
                "--end-of-options",
                branch,
                into,
            ],
        )?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            code => Err(Error::GitFailed {
                args: vec!["merge-base".to_owned(), "--is-ancestor".to_owned()],
                code,
                stderr: lossy(&output.stderr).trim().to_owned(),
            }),
        }
    }

    pub fn rename_branch(&self, name: &str, new_name: &str) -> Result<()> {
        let name = check_revision(name)?;
        let new_name = self.check_new_branch_name(new_name)?;
        self.write_git(["branch", "-m", "--end-of-options", name, new_name])?;
        Ok(())
    }

    pub fn delete_branch(&self, name: &str, expected: &CommitId) -> Result<()> {
        let name = self.check_ref_name(BRANCH_PREFIX, name)?;
        let full_ref = format!("{BRANCH_PREFIX}{name}");
        self.expect_unused_branch(&full_ref)?;
        self.expect_ref(&full_ref, Some(expected))?;
        let deleted = self.write_git([
            "update-ref",
            "--no-deref",
            "-d",
            &full_ref,
            expected.as_str(),
        ]);
        if deleted.is_err() {
            self.expect_ref(&full_ref, Some(expected))?;
        }
        deleted?;
        let section = format!("branch.{name}");
        match self.write_git(["config", "--remove-section", &section]) {
            Err(Error::GitFailed { stderr, .. }) if stderr.contains(NO_SECTION) => Ok(()),
            result => result.map(|_| ()),
        }
    }

    pub fn set_upstream(&self, branch: &str, upstream: Option<&str>) -> Result<()> {
        let branch = check_revision(branch)?;
        let option = match upstream {
            Some(upstream) => format!("--set-upstream-to={}", check_revision(upstream)?),
            None => "--unset-upstream".to_owned(),
        };
        self.write_git(["branch", &option, "--end-of-options", branch])?;
        Ok(())
    }

    pub fn delete_remote_branch(
        &self,
        remote: &str,
        branch: &str,
        expected: &CommitId,
        credential: Option<&HttpsCredential>,
    ) -> Result<()> {
        let remote = check_revision(remote)?;
        let branch = self.check_ref_name(BRANCH_PREFIX, branch)?;
        let lease = lease_option(branch, Some(expected));
        let refspec = format!(":{BRANCH_PREFIX}{branch}");
        self.transfer(
            &["push", &lease, "--", remote, &refspec],
            credential,
            &mut |_| {},
        )
    }
}
