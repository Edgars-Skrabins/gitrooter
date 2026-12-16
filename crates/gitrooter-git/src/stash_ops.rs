use crate::text::lossy;
use crate::{Error, Repository, Result};

impl Repository {
    pub fn stash_push<S: AsRef<str>>(
        &self,
        message: Option<&str>,
        include_untracked: bool,
        paths: &[S],
    ) -> Result<()> {
        let mut args = vec!["stash".to_owned(), "push".to_owned()];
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

    pub fn stash_apply(&self, index: usize) -> Result<()> {
        self.stash_command("apply", index)
    }

    pub fn stash_pop(&self, index: usize) -> Result<()> {
        self.stash_command("pop", index)
    }

    pub fn stash_drop(&self, index: usize) -> Result<()> {
        self.stash_command("drop", index)
    }

    fn stash_command(&self, action: &str, index: usize) -> Result<()> {
        self.write_git(["stash", action, "-q", &format!("stash@{{{index}}}")])?;
        Ok(())
    }
}
