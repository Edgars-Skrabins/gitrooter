use std::ffi::OsStr;

use crate::ref_names::{BRANCH_PREFIX, REMOTE_PREFIX, TAG_PREFIX, check_revision};
use crate::text::lossy;
use crate::{CommitId, Error, Operation, Repository, Result};

const FIRST_PARENT: &str = "1";

impl Repository {
    pub fn merge(&self, branch: &str, no_ff: bool) -> Result<()> {
        let branch = check_revision(branch)?;
        let mode = if no_ff { "--no-ff" } else { "--ff" };
        let message = self.merge_message(branch)?;
        let mut args = vec!["merge", "--no-edit", mode];
        if let Some(message) = &message {
            args.extend(["-m", message]);
        }
        args.extend(["--end-of-options", branch]);
        self.write_git(args)?;
        Ok(())
    }

    fn merge_message(&self, full_ref: &str) -> Result<Option<String>> {
        let source = [
            (BRANCH_PREFIX, "branch"),
            (REMOTE_PREFIX, "remote-tracking branch"),
            (TAG_PREFIX, "tag"),
        ]
        .into_iter()
        .find_map(|(prefix, kind)| Some((kind, full_ref.strip_prefix(prefix)?)));
        let Some((kind, name)) = source else {
            return Ok(None);
        };
        let output = self.write_git(["rev-parse", "--verify", "--end-of-options", full_ref])?;
        let id = lossy(&output).trim().to_owned();
        self.default_merge_message(&id, kind, name)
    }

    pub(crate) fn default_merge_message(
        &self,
        id: &str,
        kind: &str,
        name: &str,
    ) -> Result<Option<String>> {
        if self.head_state()?.commit.is_none() {
            return Ok(None);
        }
        let source = format!("{id}\t\t{kind} '{name}' of .\n");
        let output =
            self.write_git_with_input(["fmt-merge-msg", "--no-log"], Some(source.as_bytes()))?;
        Ok(Some(lossy(&output).trim_end().to_owned()))
    }

    pub fn rebase(&self, onto: &str) -> Result<()> {
        let onto = check_revision(onto)?;
        self.check_identity_for_rebase(onto)?;
        self.write_git(["rebase", "--end-of-options", onto])?;
        Ok(())
    }

    pub fn cherry_pick(&self, commits: &[CommitId]) -> Result<()> {
        if commits.is_empty() {
            return Ok(());
        }
        self.check_identity()?;
        let mut args = vec!["cherry-pick", "-m", FIRST_PARENT, "--end-of-options"];
        args.extend(commits.iter().map(CommitId::as_str));
        self.advance(args)
    }

    pub fn revert(&self, commit: &CommitId) -> Result<()> {
        self.check_identity()?;
        self.advance([
            "revert",
            "--no-edit",
            "-m",
            FIRST_PARENT,
            "--end-of-options",
            commit.as_str(),
        ])
    }

    pub fn abort_operation(&self) -> Result<()> {
        let args = match self.info()?.operation {
            Operation::None => return Err(Error::NoOperationInProgress),
            Operation::Merge => ["merge", "--abort"],
            Operation::Rebase => ["rebase", "--abort"],
            Operation::CherryPick => ["cherry-pick", "--abort"],
            Operation::Revert => ["revert", "--abort"],
            Operation::Bisect => ["bisect", "reset"],
            Operation::PatchSeries => ["am", "--abort"],
        };
        self.write_git(args)?;
        Ok(())
    }

    pub fn continue_operation(&self) -> Result<()> {
        let args = match self.info()?.operation {
            Operation::None | Operation::Bisect => return Err(Error::NoOperationInProgress),
            Operation::Merge => ["merge", "--continue"],
            Operation::Rebase => ["rebase", "--continue"],
            Operation::CherryPick => ["cherry-pick", "--continue"],
            Operation::Revert => ["revert", "--continue"],
            Operation::PatchSeries => ["am", "--continue"],
        };
        let paths = self.unmerged_paths()?;
        if !paths.is_empty() {
            return Err(Error::Conflict { paths });
        }
        self.advance(args)
    }

    pub fn skip_commit(&self) -> Result<()> {
        let args = match self.info()?.operation {
            Operation::None | Operation::Merge | Operation::Bisect => {
                return Err(Error::NoOperationInProgress);
            }
            Operation::Rebase => ["rebase", "--skip"],
            Operation::CherryPick => ["cherry-pick", "--skip"],
            Operation::Revert => ["revert", "--skip"],
            Operation::PatchSeries => ["am", "--skip"],
        };
        self.advance(args)
    }

    fn advance<I, S>(&self, args: I) -> Result<()>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        match self.write_git(args) {
            Err(Error::NothingToCommit) => match self.info()?.operation {
                operation @ (Operation::CherryPick | Operation::Revert) => {
                    Err(Error::NothingLeft { operation })
                }
                _ => Err(Error::NothingToCommit),
            },
            result => result.map(|_| ()),
        }
    }
}
