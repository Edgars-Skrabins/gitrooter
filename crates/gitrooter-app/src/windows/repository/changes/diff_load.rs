use gitrooter_git::{
    ConflictFile, Diff, DiffRequest, DiffTarget, Error, FileDiff, Hunk, Repository, Result,
};

use crate::diff_view::LineSelection;
use crate::windows::repository::changes::file_list::{ChangeArea, ChangeStatus, FileChange};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLoad {
    pub area: ChangeArea,
    pub file: FileChange,
    pub context_lines: usize,
    pub ignore_whitespace: bool,
}

impl DiffLoad {
    pub fn load(&self, repository: &Repository) -> Result<Diff> {
        if self.area == ChangeArea::Unstaged && self.file.status == ChangeStatus::Untracked {
            return repository.untracked_diff(&self.file.path);
        }
        let renamed = self.file.original_path.is_some();
        let mut request = DiffRequest::new(DiffTarget::WorkingTree {
            staged: self.area == ChangeArea::Staged,
        });
        request.path = (!renamed).then(|| self.file.path.clone());
        request.context_lines = self.context_lines;
        request.ignore_whitespace = self.ignore_whitespace;
        let mut diff = repository.diff(&request)?;
        if renamed {
            diff.files
                .retain(|file| file.new_path.as_deref() == Some(self.file.path.as_str()));
        }
        Ok(diff)
    }

    pub fn conflicts(&self, repository: &Repository) -> Option<ConflictFile> {
        if self.area != ChangeArea::Conflicted {
            return None;
        }
        repository
            .conflict_file(&self.file.path)
            .inspect_err(|error| tracing::warn!(%error, "could not read the conflicts of a file"))
            .ok()
            .flatten()
    }

    pub fn ensure_unchanged(
        &self,
        repository: &Repository,
        shown: &FileDiff,
        selection: &LineSelection,
    ) -> Result<()> {
        let current = match self.load(repository) {
            Ok(diff) => diff,
            Err(Error::Io(_)) => Diff::default(),
            Err(error) => return Err(error),
        };
        let unchanged = current
            .files
            .iter()
            .find(|file| file.path() == shown.path())
            .is_some_and(|file| same_changes(file, shown, selection));
        if unchanged {
            Ok(())
        } else {
            Err(Error::DiffChanged {
                path: self.file.path.clone(),
            })
        }
    }
}

fn same_changes(current: &FileDiff, shown: &FileDiff, selection: &LineSelection) -> bool {
    current.status == shown.status
        && current.old_path == shown.old_path
        && current.old_mode == shown.old_mode
        && current.new_mode == shown.new_mode
        && selection.lines().all(|line| {
            shown
                .hunks
                .get(line.hunk)
                .is_some_and(|hunk| current.hunks.iter().any(|other| same_hunk(other, hunk)))
        })
}

fn same_hunk(left: &Hunk, right: &Hunk) -> bool {
    left.old_start == right.old_start
        && left.new_start == right.new_start
        && left.lines == right.lines
}
