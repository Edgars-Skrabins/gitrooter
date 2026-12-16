use crate::support::{TestRepo, watch_main, write_file};

#[test]
fn reports_touched_tracked_files() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let (_watcher, changes) = watch_main(&repo);
    repo.write("a.txt", "changed\n");
    let seen = changes.wait_for("file change", |seen| {
        seen.files_changed.contains(&repo.path)
    });
    assert_eq!(seen.files_changed, vec![repo.path.clone()]);
    assert!(!seen.refs_changed);
    assert!(!seen.worktrees_changed);
    assert!(seen.index_changed.is_empty());
    assert!(seen.operation_changed.is_empty());
}

#[test]
fn reports_staging_as_an_index_change() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.write("a.txt", "changed\n");
    let (_watcher, changes) = watch_main(&repo);
    repo.git(&["add", "a.txt"]);
    let seen = changes.wait_for("index change", |seen| {
        seen.index_changed.contains(&repo.path)
    });
    assert_eq!(seen.index_changed, vec![repo.path.clone()]);
    assert!(!seen.refs_changed);
}

#[test]
fn reports_commits_as_ref_changes() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.write("a.txt", "changed\n");
    repo.git(&["add", "a.txt"]);
    let (_watcher, changes) = watch_main(&repo);
    repo.git(&["commit", "-q", "-m", "second"]);
    let seen = changes.wait_for("ref change", |seen| seen.refs_changed);
    assert!(!seen.worktrees_changed);
    assert!(seen.operation_changed.is_empty());
}

#[test]
fn reports_files_in_folders_created_after_the_watch_started() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let (_watcher, changes) = watch_main(&repo);
    std::fs::create_dir_all(repo.path.join("new/deeper")).unwrap();
    changes.wait_for("new folder", |seen| seen.files_changed.contains(&repo.path));
    changes.settle();
    write_file(&repo.path.join("new/deeper/file.txt"), "content\n");
    changes.wait_for("file in new folder", |seen| {
        seen.files_changed.contains(&repo.path)
    });
    changes.settle();
    write_file(&repo.path.join("new/deeper/file.txt"), "changed\n");
    changes.wait_for("change in new folder", |seen| {
        seen.files_changed.contains(&repo.path)
    });
}

#[test]
fn sends_one_change_set_for_a_burst() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let (_watcher, changes) = watch_main(&repo);
    for index in 0..20 {
        repo.write(&format!("burst/file-{index}.txt"), "content\n");
    }
    let first = changes.next();
    assert_eq!(first.files_changed, vec![repo.path.clone()]);
    changes.assert_quiet();
}
