use std::path::{Path, PathBuf};

use gitrooter_watch::ChangeSet;

use crate::windows::repository::reload::{ReloadKind, ReloadSet};

pub fn reloads_for(changes: &ChangeSet, work_dir: Option<&Path>) -> ReloadSet {
    let mut reloads = ReloadSet::default();
    if changes.refs_changed {
        for kind in [
            ReloadKind::Info,
            ReloadKind::Branches,
            ReloadKind::Remotes,
            ReloadKind::Tags,
            ReloadKind::Stashes,
            ReloadKind::Status,
        ] {
            reloads.insert(kind);
        }
    }
    if changes.worktrees_changed {
        reloads.insert(ReloadKind::Worktrees);
        reloads.insert(ReloadKind::Branches);
    }
    let touches =
        |paths: &[PathBuf]| work_dir.is_some_and(|dir| paths.iter().any(|path| path == dir));
    if touches(&changes.index_changed) || touches(&changes.files_changed) {
        reloads.insert(ReloadKind::Status);
    }
    if touches(&changes.operation_changed) {
        reloads.insert(ReloadKind::Info);
        reloads.insert(ReloadKind::Status);
    }
    reloads
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(changes: &ChangeSet, work_dir: Option<&Path>) -> Vec<ReloadKind> {
        reloads_for(changes, work_dir).iter().collect()
    }

    #[test]
    fn nothing_changed_reloads_nothing() {
        assert!(reloads_for(&ChangeSet::default(), Some(Path::new("repo"))).is_empty());
    }

    #[test]
    fn ref_changes_reload_refs_info_and_status() {
        let changes = ChangeSet {
            refs_changed: true,
            ..ChangeSet::default()
        };
        assert_eq!(
            kinds(&changes, None),
            [
                ReloadKind::Info,
                ReloadKind::Branches,
                ReloadKind::Remotes,
                ReloadKind::Tags,
                ReloadKind::Stashes,
                ReloadKind::Status,
            ]
        );
    }

    #[test]
    fn worktree_changes_reload_the_list_and_branch_markers() {
        let changes = ChangeSet {
            worktrees_changed: true,
            ..ChangeSet::default()
        };
        assert_eq!(
            kinds(&changes, None),
            [ReloadKind::Branches, ReloadKind::Worktrees]
        );
    }

    #[test]
    fn only_the_current_worktree_reloads_status() {
        let current = PathBuf::from("repo");
        let other = PathBuf::from("linked");
        let elsewhere = ChangeSet {
            index_changed: vec![other.clone()],
            files_changed: vec![other.clone()],
            operation_changed: vec![other],
            ..ChangeSet::default()
        };
        assert!(reloads_for(&elsewhere, Some(&current)).is_empty());
        let files = ChangeSet {
            files_changed: vec![current.clone()],
            ..ChangeSet::default()
        };
        assert_eq!(kinds(&files, Some(&current)), [ReloadKind::Status]);
        let index = ChangeSet {
            index_changed: vec![current.clone()],
            ..ChangeSet::default()
        };
        assert_eq!(kinds(&index, Some(&current)), [ReloadKind::Status]);
    }

    #[test]
    fn operation_changes_reload_info_and_status() {
        let current = PathBuf::from("repo");
        let changes = ChangeSet {
            operation_changed: vec![current.clone()],
            ..ChangeSet::default()
        };
        assert_eq!(
            kinds(&changes, Some(&current)),
            [ReloadKind::Info, ReloadKind::Status]
        );
    }

    #[test]
    fn a_bare_repository_ignores_working_copy_changes() {
        let changes = ChangeSet {
            files_changed: vec![PathBuf::from("repo")],
            ..ChangeSet::default()
        };
        assert!(reloads_for(&changes, None).is_empty());
    }
}
