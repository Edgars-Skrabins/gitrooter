use gitrooter_watch::Error;

use crate::support::{TestRepo, start_watcher, watch_main};

#[test]
fn dropping_the_watcher_stops_all_watches() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let (watcher, changes) = watch_main(&repo);
    repo.write("a.txt", "changed\n");
    drop(watcher);
    repo.write("b.txt", "after drop\n");
    changes.assert_disconnected();
}

#[test]
fn rejects_unknown_worktrees() {
    let repo = TestRepo::new();
    let (mut watcher, _changes) = start_watcher();
    assert!(matches!(
        watcher.unwatch_worktree(&repo.path),
        Err(Error::NotWatched { .. })
    ));
    assert!(matches!(
        watcher.watch_worktree(&repo.sibling("missing"), &repo.git_dir()),
        Err(Error::Io { .. })
    ));
}

#[test]
fn watching_a_worktree_again_replaces_it() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let (mut watcher, changes) = watch_main(&repo);
    watcher.watch_worktree(&repo.path, &repo.git_dir()).unwrap();
    repo.write("a.txt", "changed\n");
    let seen = changes.wait_for("file change", |seen| {
        seen.files_changed.contains(&repo.path)
    });
    assert_eq!(seen.files_changed, vec![repo.path.clone()]);
    watcher.unwatch_worktree(&repo.path).unwrap();
    assert!(matches!(
        watcher.unwatch_worktree(&repo.path),
        Err(Error::NotWatched { .. })
    ));
}
