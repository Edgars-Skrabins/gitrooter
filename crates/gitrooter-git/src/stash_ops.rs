use crate::text::lossy;
use crate::{CommitId, Error, Repository, Result};

impl Repository {
    pub fn stash_push<S: AsRef<str>>(
        &self,
        message: Option<&str>,
        include_untracked: bool,
        paths: &[S],
    ) -> Result<()> {
        let mut args = Vec::new();
        if paths.is_empty() {
            args.push("--no-literal-pathspecs".to_owned());
        }
        args.extend(["stash".to_owned(), "push".to_owned()]);
        if include_untracked {
            args.push("--include-untracked".to_owned());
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
