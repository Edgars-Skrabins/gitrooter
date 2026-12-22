use std::path::{Path, PathBuf};

use gitrooter_git::{Error, Head, Repository, WorktreeState};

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
    assert_eq!(missing.head, Some(Head::Branch("deleted".to_owned())));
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
    assert_eq!(worktree.head, Some(Head::Branch("agent".to_owned())));
    assert!(opened.prune_worktrees(true).unwrap().is_empty());
    let from_moved = Repository::open(&after).unwrap();
    assert!(find(&from_moved.worktrees().unwrap(), "after").is_current);
    assert!(from_moved.status().unwrap().files.is_empty());
}

#[test]
fn prunes_only_the_confirmed_worktrees() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let confirmed = repo.add_worktree("confirmed", &["-b", "confirmed"]);
    let later = repo.add_worktree("later", &["-b", "later"]);
    let kept = repo.add_worktree("kept", &["-b", "kept"]);
    let locked = repo.add_worktree("locked", &["--lock", "-b", "locked"]);
    std::fs::remove_dir_all(&confirmed).unwrap();
    std::fs::remove_dir_all(&locked).unwrap();
    let opened = repo.open();
    let planned: Vec<_> = opened
        .prune_worktrees(true)
        .unwrap()
        .into_iter()
        .map(|worktree| worktree.path)
        .collect();
    assert_eq!(planned.len(), 1);
    std::fs::remove_dir_all(&later).unwrap();
    let mut request = planned.clone();
    request.push(find(&opened.worktrees().unwrap(), "kept").path.clone());
    request.push(find(&opened.worktrees().unwrap(), "locked").path.clone());
    request.push(repo.sibling("unknown"));
    let pruned = opened.prune_worktrees_matching(&request).unwrap();
    assert_eq!(
        pruned
            .iter()
            .map(|worktree| worktree.path.clone())
            .collect::<Vec<_>>(),
        planned
    );
    let remaining = opened.worktrees().unwrap();
    assert_eq!(remaining.len(), 4);
    assert_eq!(find(&remaining, "later").state, WorktreeState::Missing);
    assert_eq!(find(&remaining, "kept").state, WorktreeState::Ok);
    assert!(find(&remaining, "locked").is_locked);
    assert!(kept.join("a.txt").is_file());
    assert!(!repo.path.join(".git/worktrees/confirmed").exists());
    assert!(repo.path.join(".git/worktrees/later").exists());
    assert!(
        opened
            .prune_worktrees_matching(&planned)
            .unwrap()
            .is_empty()
    );
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

struct Relocation {
    repo: TestRepo,
    missing: PathBuf,
    moved: PathBuf,
    live: PathBuf,
}

fn moved_worktree(args: &[&str]) -> Relocation {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let mut full = vec!["-b", "moved"];
    full.extend_from_slice(args);
    let before = repo.add_worktree("before", &full);
    let live = repo.add_worktree("live", &["-b", "live"]);
    let moved = repo.sibling("after");
    std::fs::rename(&before, &moved).unwrap();
    let missing = find(&repo.open().worktrees().unwrap(), "before")
        .path
        .clone();
    Relocation {
        repo,
        missing,
        moved,
        live,
    }
}

#[test]
fn relocates_the_moved_folder_of_a_missing_worktree() {
    for args in [&[] as &[&str], &["--lock"]] {
        let relocation = moved_worktree(args);
        let opened = relocation.repo.open();
        opened
            .relocate_worktree(&relocation.missing, &relocation.moved)
            .unwrap();
        let worktrees = opened.worktrees().unwrap();
        assert_eq!(worktrees.len(), 3);
        assert_eq!(find(&worktrees, "after").state, WorktreeState::Ok);
        assert_eq!(find(&worktrees, "live").state, WorktreeState::Ok);
        assert!(matches!(
            opened.relocate_worktree(&relocation.missing, &relocation.moved),
            Err(Error::WorktreeNotMissing { .. })
        ));
    }
}

#[test]
fn refuses_folders_that_are_not_the_missing_worktree() {
    let relocation = moved_worktree(&[]);
    let repo = &relocation.repo;
    let copy = repo.sibling("live-copy");
    copy_dir(&relocation.live, &copy);
    let plain = repo.sibling("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let opened = repo.open();
    let before = opened.worktrees().unwrap();
    for wrong in [
        &copy,
        &plain,
        &relocation.live,
        &repo.path,
        &repo.sibling("nowhere"),
    ] {
        let result = opened.relocate_worktree(&relocation.missing, wrong);
        assert!(
            matches!(result, Err(Error::NotTheMissingWorktree { .. })),
            "{}: {result:?}",
            wrong.display()
        );
        assert_eq!(opened.worktrees().unwrap(), before);
    }
}

#[test]
fn never_repoints_a_live_worktree() {
    let relocation = moved_worktree(&[]);
    let repo = &relocation.repo;
    let copy = repo.sibling("live-copy");
    copy_dir(&relocation.live, &copy);
    let opened = repo.open();
    let before = opened.worktrees().unwrap();
    let live = find(&before, "live").path.clone();
    assert!(matches!(
        opened.relocate_worktree(&live, &copy),
        Err(Error::WorktreeNotMissing { .. })
    ));
    assert_eq!(opened.worktrees().unwrap(), before);
}
