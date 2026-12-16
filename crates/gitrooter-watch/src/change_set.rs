use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeSet {
    pub refs_changed: bool,
    pub worktrees_changed: bool,
    pub index_changed: Vec<PathBuf>,
    pub files_changed: Vec<PathBuf>,
    pub operation_changed: Vec<PathBuf>,
}

impl ChangeSet {
    pub fn is_empty(&self) -> bool {
        !self.refs_changed
            && !self.worktrees_changed
            && self.index_changed.is_empty()
            && self.files_changed.is_empty()
            && self.operation_changed.is_empty()
    }

    pub(crate) fn merge(&mut self, other: ChangeSet) {
        self.refs_changed |= other.refs_changed;
        self.worktrees_changed |= other.worktrees_changed;
        for path in &other.index_changed {
            insert_path(&mut self.index_changed, path);
        }
        for path in &other.files_changed {
            insert_path(&mut self.files_changed, path);
        }
        for path in &other.operation_changed {
            insert_path(&mut self.operation_changed, path);
        }
    }
}

pub(crate) fn insert_path(paths: &mut Vec<PathBuf>, path: &Path) {
    if !paths.iter().any(|existing| existing == path) {
        paths.push(path.to_path_buf());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_by_default() {
        assert!(ChangeSet::default().is_empty());
        let changes = ChangeSet {
            operation_changed: vec![PathBuf::from("a")],
            ..ChangeSet::default()
        };
        assert!(!changes.is_empty());
    }

    #[test]
    fn merges_flags_and_deduplicates_work_dirs() {
        let mut changes = ChangeSet {
            refs_changed: true,
            files_changed: vec![PathBuf::from("a")],
            ..ChangeSet::default()
        };
        changes.merge(ChangeSet {
            worktrees_changed: true,
            index_changed: vec![PathBuf::from("b")],
            files_changed: vec![PathBuf::from("a"), PathBuf::from("b")],
            operation_changed: vec![PathBuf::from("c")],
            ..ChangeSet::default()
        });
        assert_eq!(
            changes,
            ChangeSet {
                refs_changed: true,
                worktrees_changed: true,
                index_changed: vec![PathBuf::from("b")],
                files_changed: vec![PathBuf::from("a"), PathBuf::from("b")],
                operation_changed: vec![PathBuf::from("c")],
            }
        );
    }
}
