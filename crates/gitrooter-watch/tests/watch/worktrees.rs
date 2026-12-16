use std::path::PathBuf;

use gitrooter_watch::RepositoryWatcher;

use crate::support::{Changes, TestRepo, start_watcher};

fn repo_with_branches() -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["branch", "other"]);
    repo.commit_file("b.txt", "b\n", "second");
    repo
}

fn watch_all(repo: &TestRepo, linked: &[(&PathBuf, &str)]) -> (RepositoryWatcher, Changes) {
    let (mut watcher, changes) = start_watcher();
    watcher.watch_repository(&repo.git_dir()).unwrap();
    watcher.watch_worktree(&repo.path, &repo.git_dir()).unwrap();
    for (work_dir, name) in linked {
        watcher
            .watch_worktree(work_dir, &repo.linked_git_dir(name))
            .unwrap();
    }
    changes.settle();
    (watcher, changes)
}

#[test]
fn reports_adding_a_worktree() {
    let repo = repo_with_branches();
    let (_watcher, changes) = watch_all(&repo, &[]);
    repo.add_worktree("added", &["-b", "added"]);
    let seen = changes.wait_for("worktree added", |seen| seen.worktrees_changed);
    assert!(seen.index_changed.is_empty());
    assert!(seen.files_changed.is_empty());
}

#[test]
fn reports_removing_a_worktree() {
    let repo = repo_with_branches();
    let removed = repo.add_worktree("removed", &["-b", "removed"]);
    let (_watcher, changes) = watch_all(&repo, &[]);
    repo.git(&["worktree", "remove", &removed.to_string_lossy()]);
    changes.wait_for("worktree removed", |seen| seen.worktrees_changed);
}

#[test]
fn reports_a_branch_switch_in_a_linked_worktree_for_that_worktree() {
    let repo = repo_with_branches();
    let linked = repo.add_worktree("linked", &["-b", "feature"]);
    let (_watcher, changes) = watch_all(&repo, &[(&linked, "linked")]);
    repo.git_in(&linked, &["switch", "-q", "other"]);
    let seen = changes.wait_for("linked branch switch", |seen| {
        seen.worktrees_changed
            && seen.refs_changed
            && seen.index_changed.contains(&linked)
            && seen.files_changed.contains(&linked)
    });
    assert!(!seen.index_changed.contains(&repo.path));
    assert!(!seen.files_changed.contains(&repo.path));
}

#[test]
fn maps_linked_worktree_changes_to_their_work_dir() {
    let repo = repo_with_branches();
    let linked = repo.add_worktree("linked", &["-b", "feature"]);
    let (_watcher, changes) = watch_all(&repo, &[(&linked, "linked")]);
    std::fs::write(linked.join("a.txt"), "linked change\n").unwrap();
    let seen = changes.wait_for("linked file change", |seen| {
        seen.files_changed.contains(&linked)
    });
    assert_eq!(seen.files_changed, vec![linked.clone()]);
    changes.settle();
    repo.git_in(&linked, &["add", "a.txt"]);
    let seen = changes.wait_for("linked index change", |seen| {
        seen.index_changed.contains(&linked)
    });
    assert_eq!(seen.index_changed, vec![linked.clone()]);
}

#[test]
fn stops_reporting_unwatched_worktrees() {
    let repo = repo_with_branches();
    let linked = repo.add_worktree("linked", &["-b", "feature"]);
    let (mut watcher, changes) = watch_all(&repo, &[(&linked, "linked")]);
    watcher.unwatch_worktree(&linked).unwrap();
    changes.settle();
    std::fs::write(linked.join("a.txt"), "unwatched change\n").unwrap();
    changes.assert_quiet();
    repo.write("a.txt", "main change\n");
    changes.wait_for("main file change", |seen| {
        seen.files_changed.contains(&repo.path)
    });
}
