use crate::write::split_nul;
use crate::{Repository, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConflictSide {
    Ours,
    Theirs,
}

impl ConflictSide {
    fn flag(self) -> &'static str {
        match self {
            ConflictSide::Ours => "--ours",
            ConflictSide::Theirs => "--theirs",
        }
    }

    fn stage(self) -> &'static str {
        match self {
            ConflictSide::Ours => "2",
            ConflictSide::Theirs => "3",
        }
    }
}

impl Repository {
    pub fn resolve_with(&self, path: &str, side: ConflictSide) -> Result<()> {
        let entries = split_nul(&self.write_git(["ls-files", "-u", "-z", "--", path])?);
        if entries.is_empty() {
            return Ok(());
        }
        let has_side = entries.iter().any(|entry| {
            entry
                .split_once('\t')
                .and_then(|(info, _)| info.split(' ').nth(2))
                == Some(side.stage())
        });
        if has_side {
            self.write_git(["checkout", side.flag(), "--", path])?;
            self.mark_resolved(path)
        } else {
            self.write_git(["rm", "-q", "--", path])?;
            Ok(())
        }
    }

    pub fn mark_resolved(&self, path: &str) -> Result<()> {
        self.write_git(["add", "-A", "--", path])?;
        Ok(())
    }
}
