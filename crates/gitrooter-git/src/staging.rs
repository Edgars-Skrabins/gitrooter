use crate::write::{path_args, split_nul};
use crate::{Repository, Result};

impl Repository {
    pub fn stage_paths<S: AsRef<str>>(&self, paths: &[S]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.write_git(path_args(&["add", "-A"], paths))?;
        Ok(())
    }

    pub fn unstage_paths<S: AsRef<str>>(&self, paths: &[S]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.write_git(path_args(&["reset", "-q"], paths))?;
        Ok(())
    }

    pub fn stage_all(&self) -> Result<()> {
        self.write_git(["add", "-A"])?;
        Ok(())
    }

    pub fn unstage_all(&self) -> Result<()> {
        self.write_git(["reset", "-q"])?;
        Ok(())
    }

    pub fn stage_patch(&self, patch: impl AsRef<[u8]>) -> Result<()> {
        self.apply_patch(&["--cached"], patch.as_ref())
    }

    pub fn unstage_patch(&self, patch: impl AsRef<[u8]>) -> Result<()> {
        self.apply_patch(&["--cached", "--reverse"], patch.as_ref())
    }

    pub fn discard_patch(&self, patch: impl AsRef<[u8]>) -> Result<()> {
        self.apply_patch(&["--reverse"], patch.as_ref())
    }

    pub fn discard_paths<S: AsRef<str>>(&self, paths: &[S]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let intended = split_nul(&self.write_git(path_args(
            &[
                "diff",
                "--name-only",
                "--no-ext-diff",
                "--no-renames",
                "--diff-filter=A",
                "-z",
            ],
            paths,
        ))?);
        if !intended.is_empty() {
            self.write_git(path_args(&["reset", "-q"], &intended))?;
            self.write_git(path_args(&["clean", "-f", "-x", "-q"], &intended))?;
        }
        let tracked = split_nul(&self.write_git(path_args(&["ls-files", "-z"], paths))?);
        if !tracked.is_empty() {
            self.write_git(path_args(&["checkout", "-q"], &tracked))?;
        }
        self.write_git(path_args(&["clean", "-f", "-d", "-q"], paths))?;
        Ok(())
    }

    fn apply_patch(&self, options: &[&str], patch: &[u8]) -> Result<()> {
        let mut args = vec!["apply"];
        args.extend_from_slice(options);
        args.extend(["--recount", "--whitespace=nowarn", "-"]);
        self.write_git_with_input(args, Some(patch))?;
        Ok(())
    }
}
