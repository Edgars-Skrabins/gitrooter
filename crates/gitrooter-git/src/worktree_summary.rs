use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::worktree::head_commit;
use crate::{Error, FileState, FileStatus, Operation, Repository, Result, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeSummary {
    pub staged: usize,
    pub unstaged: usize,
    pub untracked: usize,
    pub conflicted: usize,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub base_branch: Option<String>,
    pub base_ahead: usize,
    pub base_behind: usize,
    pub operation: Operation,
    pub last_modified: Option<Timestamp>,
}

impl Repository {
    pub fn worktree_summary(
        &self,
        path: &Path,
        base_branch: Option<&str>,
    ) -> Result<WorktreeSummary> {
        let worktree = self.open_worktree(path)?;
        let work_dir = worktree.work_dir()?;
        let status = worktree.status()?;
        let operation = worktree.info()?.operation;
        let mut repo = worktree.gix();
        let head = status
            .head
            .as_ref()
            .map(|id| id.to_object_id())
            .transpose()?;
        let (base_ahead, base_behind) = match (base_branch, head) {
            (Some(base), Some(head)) => {
                let base_id = repo
                    .rev_parse_single(base)
                    .map_err(|_| Error::InvalidRevision {
                        revision: base.to_owned(),
                    })?
                    .detach();
                let counts = self.ahead_behind().count(&mut repo, head, base_id)?;
                (counts.ahead, counts.behind)
            }
            _ => (0, 0),
        };
        let last_modified = match newest_change(&work_dir, &status.files) {
            Some(time) => Some(time),
            None => head
                .map(|id| head_commit(&repo, id))
                .transpose()?
                .map(|commit| commit.time),
        };
        Ok(WorktreeSummary {
            staged: count(&status.files, is_staged),
            unstaged: count(&status.files, is_unstaged),
            untracked: count(&status.files, |file| file.work_tree == FileState::Untracked),
            conflicted: count(&status.files, |file| file.is_conflicted),
            upstream: status.upstream,
            ahead: status.ahead,
            behind: status.behind,
            base_branch: base_branch.map(str::to_owned),
            base_ahead,
            base_behind,
            operation,
            last_modified,
        })
    }
}

fn count(files: &[FileStatus], predicate: impl Fn(&FileStatus) -> bool) -> usize {
    files.iter().filter(|file| predicate(file)).count()
}

fn is_change(state: FileState) -> bool {
    !matches!(
        state,
        FileState::Unmodified | FileState::Untracked | FileState::Ignored
    )
}

fn is_staged(file: &FileStatus) -> bool {
    !file.is_conflicted && is_change(file.index)
}

fn is_unstaged(file: &FileStatus) -> bool {
    !file.is_conflicted && is_change(file.work_tree)
}

fn newest_change(work_dir: &Path, files: &[FileStatus]) -> Option<Timestamp> {
    files
        .iter()
        .filter_map(|file| modified_seconds(&work_dir.join(&file.path)))
        .max()
        .map(|seconds| Timestamp {
            seconds,
            offset_seconds: 0,
        })
}

fn modified_seconds(path: &Path) -> Option<i64> {
    let modified = std::fs::symlink_metadata(path).ok()?.modified().ok()?;
    let duration = modified.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(duration.as_secs()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(index: FileState, work_tree: FileState, is_conflicted: bool) -> FileStatus {
        FileStatus {
            path: "f".to_owned(),
            original_path: None,
            index,
            work_tree,
            is_conflicted,
        }
    }

    #[test]
    fn classifies_file_states() {
        let both = file(FileState::Modified, FileState::Modified, false);
        assert!(is_staged(&both) && is_unstaged(&both));
        let staged = file(FileState::Added, FileState::Unmodified, false);
        assert!(is_staged(&staged) && !is_unstaged(&staged));
        let untracked = file(FileState::Untracked, FileState::Untracked, false);
        assert!(!is_staged(&untracked) && !is_unstaged(&untracked));
        let conflicted = file(FileState::Unmerged, FileState::Unmerged, true);
        assert!(!is_staged(&conflicted) && !is_unstaged(&conflicted));
    }
}
