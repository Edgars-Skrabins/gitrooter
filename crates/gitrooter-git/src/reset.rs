use crate::{CommitId, Repository, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

impl ResetMode {
    fn flag(self) -> &'static str {
        match self {
            ResetMode::Soft => "--soft",
            ResetMode::Mixed => "--mixed",
            ResetMode::Hard => "--hard",
        }
    }
}

impl Repository {
    pub fn reset(&self, commit: &CommitId, mode: ResetMode) -> Result<()> {
        self.write_git([
            "reset",
            "-q",
            mode.flag(),
            "--end-of-options",
            commit.as_str(),
        ])?;
        Ok(())
    }
}
