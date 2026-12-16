use crate::{CommitId, Error, Operation, Repository, Result};

impl Repository {
    pub fn merge(&self, branch: &str, no_ff: bool) -> Result<()> {
        let mode = if no_ff { "--no-ff" } else { "--ff" };
        self.write_git(["merge", "--no-edit", mode, branch])?;
        Ok(())
    }

    pub fn rebase(&self, onto: &str) -> Result<()> {
        self.write_git(["rebase", onto])?;
        Ok(())
    }

    pub fn cherry_pick(&self, commits: &[CommitId]) -> Result<()> {
        if commits.is_empty() {
            return Ok(());
        }
        let mut args = vec!["cherry-pick"];
        args.extend(commits.iter().map(CommitId::as_str));
        self.write_git(args)?;
        Ok(())
    }

    pub fn revert(&self, commit: &CommitId) -> Result<()> {
        self.write_git(["revert", "--no-edit", commit.as_str()])?;
        Ok(())
    }

    pub fn abort_operation(&self) -> Result<()> {
        let args = match self.info()?.operation {
            Operation::None => return Err(Error::NoOperationInProgress),
            Operation::Merge => ["merge", "--abort"],
            Operation::Rebase => ["rebase", "--abort"],
            Operation::CherryPick => ["cherry-pick", "--abort"],
            Operation::Revert => ["revert", "--abort"],
            Operation::Bisect => ["bisect", "reset"],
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
        };
        let paths = self.unmerged_paths()?;
        if !paths.is_empty() {
            return Err(Error::Conflict { paths });
        }
        self.write_git(args)?;
        Ok(())
    }
}
