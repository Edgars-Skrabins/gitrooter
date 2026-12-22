use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind};

use crate::submodules::SUBMODULE_MODE;
use crate::write::split_nul;
use crate::{Repository, Result};

const MARKERS: [&[u8]; 2] = [b"<<<<<<< ", b">>>>>>> "];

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
        let entries: Vec<Vec<&str>> = entries
            .iter()
            .filter_map(|entry| Some(entry.split_once('\t')?.0.split(' ').collect()))
            .collect();
        let has_submodule = entries.iter().any(|entry| entry[0] == SUBMODULE_MODE);
        let chosen = entries
            .iter()
            .find(|entry| entry.get(2) == Some(&side.stage()));
        if let Some([SUBMODULE_MODE, commit, ..]) = chosen.map(Vec::as_slice) {
            let entry = format!("{SUBMODULE_MODE},{commit},{path}");
            self.write_git(["update-index", "--add", "--cacheinfo", &entry])?;
            Ok(())
        } else if chosen.is_none() && has_submodule {
            self.write_git(["update-index", "--force-remove", "--", path])?;
            Ok(())
        } else if chosen.is_some() {
            self.write_git(["checkout", side.flag(), "--", path])?;
            self.mark_resolved(path)
        } else {
            self.write_git(["rm", "-q", "--", path])?;
            Ok(())
        }
    }

    pub fn has_conflict_markers(&self, path: &str) -> Result<bool> {
        let file = match File::open(self.work_dir()?.join(path)) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        let mut reader = BufReader::new(file);
        let mut line = Vec::new();
        while reader.read_until(b'\n', &mut line)? > 0 {
            if MARKERS.iter().any(|marker| line.starts_with(marker)) {
                return Ok(true);
            }
            line.clear();
        }
        Ok(false)
    }

    pub fn mark_resolved(&self, path: &str) -> Result<()> {
        self.write_git(["add", "-A", "--", path])?;
        Ok(())
    }
}
