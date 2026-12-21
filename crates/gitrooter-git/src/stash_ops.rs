use crate::ref_names::BRANCH_PREFIX;
use crate::text::lossy;
use crate::{CommitId, Diff, DiffRequest, DiffTarget, Error, Repository, Result};

const UNTRACKED_PARENT: &str = "^3";

impl Repository {
    pub fn stash_push<S: AsRef<str>>(
        &self,
        message: Option<&str>,
        include_untracked: bool,
        keep_index: bool,
        paths: &[S],
    ) -> Result<CommitId> {
        let before = self.stashes()?;
        let mut args = Vec::new();
        if paths.is_empty() {
            args.push("--no-literal-pathspecs".to_owned());
        }
        args.extend(["stash".to_owned(), "push".to_owned()]);
        if include_untracked {
            args.push("--include-untracked".to_owned());
        }
        if keep_index {
            args.push("--keep-index".to_owned());
        }
        if let Some(message) = message {
            args.push(format!("--message={message}"));
        }
        if !paths.is_empty() {
            args.push("--".to_owned());
            args.extend(paths.iter().map(|path| path.as_ref().to_owned()));
        }
        let output = self.write_git(args)?;
        if lossy(&output).contains("No local changes to save") {
            return Err(Error::NothingToCommit);
        }
        let mut added = self.stashes()?;
        added.retain(|stash| !before.iter().any(|earlier| earlier.id == stash.id));
        let own = added
            .iter()
            .position(|stash| message == Some(stash.message.as_str()))
            .unwrap_or(0);
        if added.is_empty() {
            return Err(Error::UnexpectedOutput {
                message: "the new stash is missing from the stash list".to_owned(),
            });
        }
        Ok(added.swap_remove(own).id)
    }

    pub fn stash_restore(&self, id: &CommitId) -> Result<()> {
        let index = self
            .stashes()?
            .iter()
            .position(|stash| stash.id == *id)
            .ok_or(Error::StashChanged { index: 0 })?;
        let name = self.check_stash(index, id)?;
        self.write_git(["stash", "pop", "--index", "-q", &name])?;
        Ok(())
    }

    pub fn stash_apply(&self, index: usize, id: &CommitId) -> Result<()> {
        self.check_stash(index, id)?;
        self.write_git(["stash", "apply", "-q", id.as_str()])?;
        Ok(())
    }

    pub fn stash_pop(&self, index: usize, id: &CommitId) -> Result<()> {
        self.stash_command("pop", index, id)
    }

    pub fn stash_drop(&self, index: usize, id: &CommitId) -> Result<()> {
        self.stash_command("drop", index, id)
    }

    pub fn stash_branch(&self, name: &str, index: usize, id: &CommitId) -> Result<()> {
        let name = self.check_ref_name(BRANCH_PREFIX, name)?;
        let stash = self.check_stash(index, id)?;
        let full_ref = format!("{BRANCH_PREFIX}{name}");
        let existed = self.ref_target(&full_ref)?.is_some();
        self.write_git(["stash", "branch", name, &stash])
            .map(|_| ())
            .map_err(|cause| {
                let created = !existed && self.ref_target(&full_ref).is_ok_and(|id| id.is_some());
                if created {
                    Error::StashBranchIncomplete {
                        branch: name.to_owned(),
                        cause: Box::new(cause),
                    }
                } else {
                    cause
                }
            })
    }

    pub fn stash_diff(&self, id: &CommitId) -> Result<Diff> {
        let mut diff = self.diff(&DiffRequest::new(DiffTarget::Commit(id.clone())))?;
        if let Some(untracked) = self.untracked_parent(id)? {
            let added = self.diff(&DiffRequest::new(DiffTarget::Commit(untracked)))?;
            diff.files.extend(added.files);
        }
        Ok(diff)
    }

    fn untracked_parent(&self, id: &CommitId) -> Result<Option<CommitId>> {
        let revision = format!("{id}{UNTRACKED_PARENT}");
        let output = self.cli().output(
            &self.command_dir(),
            [
                "rev-parse",
                "--verify",
                "--quiet",
                "--end-of-options",
                &revision,
            ],
        )?;
        if !output.status.success() {
            return Ok(None);
        }
        lossy(&output.stdout).trim().parse().map(Some)
    }

    fn stash_command(&self, action: &str, index: usize, id: &CommitId) -> Result<()> {
        let name = self.check_stash(index, id)?;
        self.write_git(["stash", action, "-q", &name])?;
        Ok(())
    }

    fn check_stash(&self, index: usize, id: &CommitId) -> Result<String> {
        let name = format!("stash@{{{index}}}");
        let output = self.cli().output(
            &self.command_dir(),
            [
                "rev-parse",
                "--verify",
                "--quiet",
                "--end-of-options",
                &name,
            ],
        )?;
        if output.status.success() && lossy(&output.stdout).trim() == id.as_str() {
            Ok(name)
        } else {
            Err(Error::StashChanged { index })
        }
    }
}
