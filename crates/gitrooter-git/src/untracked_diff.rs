use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::diff::{MAX_FILE_BYTES, diff_options, parse_diff};
use crate::temporary_index::TemporaryIndex;
use crate::text::{BINARY_PROBE_BYTES, is_binary};
use crate::{ChangeKind, Diff, DiffRequest, DiffTarget, Error, FileDiff, Repository, Result};

impl Repository {
    pub fn untracked_diff(&self, path: &str) -> Result<Diff> {
        let work_dir = self.work_dir()?;
        let full = work_dir.join(path);
        let metadata = std::fs::symlink_metadata(&full)?;
        if metadata.is_dir() {
            return Err(Error::NestedRepository {
                path: path.to_owned(),
            });
        }
        if metadata.is_file() && metadata.len() > MAX_FILE_BYTES as u64 {
            return Ok(oversized_diff(path, starts_binary(&full)?));
        }
        let index = TemporaryIndex::of(self)?;
        index.run(
            self.cli(),
            &work_dir,
            &["add", "--intent-to-add", "--force", "--", path],
            None,
        )?;
        let mut args = diff_options(&DiffRequest::new(DiffTarget::WorkingTree { staged: false }));
        args.extend(["--".to_owned(), path.to_owned()]);
        let output = index.run(self.cli(), &work_dir, &args, None)?;
        Ok(parse_diff(&output))
    }
}

fn starts_binary(path: &Path) -> Result<bool> {
    let mut start = Vec::new();
    File::open(path)?
        .take(BINARY_PROBE_BYTES as u64)
        .read_to_end(&mut start)?;
    Ok(is_binary(&start))
}

fn oversized_diff(path: &str, is_binary: bool) -> Diff {
    Diff {
        files: vec![FileDiff {
            old_path: None,
            new_path: Some(path.to_owned()),
            status: ChangeKind::Added,
            old_mode: None,
            new_mode: None,
            is_binary,
            truncated: !is_binary,
            ignores_whitespace: false,
            additions: 0,
            deletions: 0,
            hunks: Vec::new(),
        }],
    }
}
