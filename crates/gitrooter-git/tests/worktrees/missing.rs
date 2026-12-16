use std::path::Path;

use gitrooter_git::{Head, Repository, WorktreeState};

use crate::fixtures::{find, text};
use crate::support::{TestRepo, same_path};

const GONE: &str = "gitdir file points to non-existent location";

#[test]
fn reports_a_deleted_folder_as_missing_and_prunable() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let deleted = repo.add_worktree("deleted", &["-b", "deleted"]);
    repo.add_worktree("kept", &["-b", "kept"]);
    std::fs::remove_dir_all(&deleted).unwrap();
    let worktrees = repo.open().worktrees().unwrap();
    assert_eq!(worktrees.len(), 3);
    let missing = find(&worktrees, "deleted");
    assert_eq!(missing.state, WorktreeState::Missing);
    assert!(missing.is_prunable);
    assert_eq!(missing.prunable_reason.as_deref(), Some(GONE));
    assert!(!missing.is_current);
    assert_eq!(missing.head, Head::Branch("deleted".to_owned()));
    assert!(missing.head_commit.is_some());
    let kept = find(&worktrees, "kept");
    assert_eq!(kept.state, WorktreeState::Ok);
    assert!(!kept.is_prunable);
}

#[test]
fn prunes_deleted_worktrees_after_a_dry_run() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let first = repo.add_worktree("first", &["-b", "first"]);
    let second = repo.add_worktree("second", &["--detach"]);
    repo.add_worktree("kept", &["-b", "kept"]);
    std::fs::remove_dir_all(&first).unwrap();
    std::fs::remove_dir_all(&second).unwrap();
    let opened = repo.open();

    let planned = opened.prune_worktrees(true).unwrap();
    let mut names: Vec<String> = planned
        .iter()
        .map(|worktree| text(Path::new(worktree.path.file_name().unwrap())))
        .collect();
    names.sort();
    assert_eq!(names, ["first", "second"]);
    assert!(
        planned
            .iter()
            .all(|worktree| worktree.state == WorktreeState::Missing)
    );
    assert_eq!(opened.worktrees().unwrap().len(), 4);
    assert!(repo.path.join(".git/worktrees/first").exists());

    let pruned = opened.prune_worktrees(false).unwrap();
    assert_eq!(pruned, planned);
    let remaining = opened.worktrees().unwrap();
    assert_eq!(remaining.len(), 2);
    assert_eq!(find(&remaining, "kept").state, WorktreeState::Ok);
    assert!(!repo.path.join(".git/worktrees/first").exists());
    assert!(!repo.path.join(".git/worktrees/second").exists());
    assert!(opened.prune_worktrees(false).unwrap().is_empty());
}

#[test]
fn keeps_locked_worktrees_whose_folder_is_gone() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let locked = repo.add_worktree("locked", &["--lock", "-b", "locked"]);
    std::fs::remove_dir_all(&locked).unwrap();
    let opened = repo.open();
    let worktree = find(&opened.worktrees().unwrap(), "locked").clone();
    assert_eq!(worktree.state, WorktreeState::Missing);
    assert!(worktree.is_locked);
    assert!(!worktree.is_prunable);
    assert!(opened.prune_worktrees(true).unwrap().is_empty());
    assert!(opened.prune_worktrees(false).unwrap().is_empty());
    assert_eq!(opened.worktrees().unwrap().len(), 2);
}

#[test]
fn repairs_a_moved_worktree() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let before = repo.add_worktree("before", &["-b", "agent"]);
    let after = repo.sibling("after");
    std::fs::rename(&before, &after).unwrap();
    let opened = repo.open();

    let moved = opened.worktrees().unwrap();
    let missing = find(&moved, "before");
    assert_eq!(missing.state, WorktreeState::Missing);
    assert!(missing.is_prunable);

    opened.repair_worktree(&after).unwrap();
    let repaired = opened.worktrees().unwrap();
    assert_eq!(repaired.len(), 2);
    let worktree = find(&repaired, "after");
    assert!(same_path(&worktree.path, &after));
    assert_eq!(worktree.state, WorktreeState::Ok);
    assert!(!worktree.is_prunable);
    assert_eq!(worktree.head, Head::Branch("agent".to_owned()));
    assert!(opened.prune_worktrees(true).unwrap().is_empty());
    let from_moved = Repository::open(&after).unwrap();
    assert!(find(&from_moved.worktrees().unwrap(), "after").is_current);
    assert!(from_moved.status().unwrap().files.is_empty());
}
