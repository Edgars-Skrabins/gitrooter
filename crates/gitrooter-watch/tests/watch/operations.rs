use crate::support::{TestRepo, start_watcher, watch_main, write_file};

fn conflicting_branches(repo: &TestRepo) {
    repo.commit_file("a.txt", "base\n", "base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit_file("a.txt", "feature\n", "feature");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_file("a.txt", "main\n", "main");
}

#[test]
fn reports_merge_start_and_abort_as_operation_changes() {
    let repo = TestRepo::new();
    conflicting_branches(&repo);
    let (_watcher, changes) = watch_main(&repo);
    repo.git_allow_failure(&["merge", "feature"]);
    assert!(repo.git_dir().join("MERGE_HEAD").is_file());
    let seen = changes.wait_for("merge start", |seen| {
        seen.operation_changed.contains(&repo.path)
    });
    assert_eq!(seen.operation_changed, vec![repo.path.clone()]);
    changes.settle();
    repo.git(&["merge", "--abort"]);
    changes.wait_for("merge abort", |seen| {
        seen.operation_changed.contains(&repo.path)
    });
}

#[test]
fn reports_rebase_and_sequencer_folders_as_operation_changes() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let (_watcher, changes) = watch_main(&repo);
    for path in [
        "rebase-merge/head-name",
        "sequencer/todo",
        "CHERRY_PICK_HEAD",
    ] {
        write_file(&repo.git_dir().join(path), "content\n");
        changes.wait_for(path, |seen| seen.operation_changed.contains(&repo.path));
        changes.settle();
    }
}

#[test]
fn reports_operations_in_linked_worktrees_for_that_worktree() {
    let repo = TestRepo::new();
    conflicting_branches(&repo);
    let linked = repo.sibling("linked");
    repo.git(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "other",
        &linked.to_string_lossy(),
        "feature~1",
    ]);
    let (mut watcher, changes) = start_watcher();
    watcher.watch_repository(&repo.git_dir()).unwrap();
    watcher.watch_worktree(&repo.path, &repo.git_dir()).unwrap();
    watcher
        .watch_worktree(&linked, &repo.linked_git_dir("linked"))
        .unwrap();
    changes.settle();
    repo.git_in(
        &linked,
        &["merge", "-q", "--no-commit", "--no-ff", "feature"],
    );
    assert!(repo.linked_git_dir("linked").join("MERGE_HEAD").is_file());
    let seen = changes.wait_for("linked merge", |seen| {
        seen.operation_changed.contains(&linked)
    });
    assert!(!seen.operation_changed.contains(&repo.path));
    assert!(!repo.git_dir().join("MERGE_HEAD").exists());
}
