use gitrooter_git::Error;

use crate::support::TestRepo;

fn with_changes() -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.commit_file("b.txt", "b\n", "second");
    repo.write("a.txt", "changed a\n");
    repo.write("b.txt", "changed b\n");
    repo.write("new.txt", "new\n");
    repo
}

#[test]
fn pushes_tracked_changes_with_a_message() {
    let repo = with_changes();
    let open = repo.open();
    let none: [&str; 0] = [];
    open.stash_push(Some("my work"), false, &none).unwrap();
    assert_eq!(repo.read("a.txt"), "a\n");
    assert_eq!(repo.read("b.txt"), "b\n");
    assert!(repo.exists("new.txt"));
    let stashes = open.stashes().unwrap();
    assert_eq!(stashes.len(), 1);
    assert_eq!(stashes[0].message, "my work");
}

#[test]
fn pushes_untracked_files_and_selected_paths() {
    let repo = with_changes();
    let open = repo.open();
    open.stash_push(None, true, &["a.txt", "new.txt"]).unwrap();
    assert_eq!(repo.read("a.txt"), "a\n");
    assert_eq!(repo.read("b.txt"), "changed b\n");
    assert!(!repo.exists("new.txt"));
    open.stash_pop(0).unwrap();
    assert_eq!(repo.read("a.txt"), "changed a\n");
    assert!(repo.exists("new.txt"));
    assert!(open.stashes().unwrap().is_empty());
}

#[test]
fn applies_pops_and_drops_by_index() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let open = repo.open();
    let none: [&str; 0] = [];
    repo.write("a.txt", "older\n");
    open.stash_push(Some("older"), false, &none).unwrap();
    repo.write("a.txt", "newer\n");
    open.stash_push(Some("newer"), false, &none).unwrap();
    open.stash_apply(1).unwrap();
    assert_eq!(repo.read("a.txt"), "older\n");
    assert_eq!(open.stashes().unwrap().len(), 2);
    repo.git(&["checkout", "--", "a.txt"]);
    open.stash_drop(1).unwrap();
    let stashes = open.stashes().unwrap();
    assert_eq!(stashes.len(), 1);
    assert_eq!(stashes[0].message, "newer");
    open.stash_pop(0).unwrap();
    assert_eq!(repo.read("a.txt"), "newer\n");
    assert!(open.stashes().unwrap().is_empty());
}

#[test]
fn reports_when_there_is_nothing_to_stash() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let none: [&str; 0] = [];
    let error = repo.open().stash_push(None, false, &none).unwrap_err();
    assert!(matches!(error, Error::NothingToCommit), "{error:?}");
}

#[test]
fn reports_conflicts_when_popping() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let open = repo.open();
    let none: [&str; 0] = [];
    repo.write("a.txt", "stashed\n");
    open.stash_push(None, false, &none).unwrap();
    repo.commit_file("a.txt", "committed\n", "second");
    let error = open.stash_pop(0).unwrap_err();
    assert!(
        matches!(&error, Error::Conflict { paths } if paths == &["a.txt"]),
        "{error:?}"
    );
    assert_eq!(open.stashes().unwrap().len(), 1);
}

#[test]
fn refuses_to_apply_over_local_changes() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let open = repo.open();
    let none: [&str; 0] = [];
    repo.write("a.txt", "stashed\n");
    open.stash_push(None, false, &none).unwrap();
    repo.write("a.txt", "local\n");
    let error = open.stash_apply(0).unwrap_err();
    assert!(matches!(error, Error::UncommittedChanges), "{error:?}");
}

#[test]
fn pushes_glob_like_paths_literally() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.commit_file("[ab].txt", "glob\n", "second");
    repo.write("a.txt", "changed a\n");
    repo.write("[ab].txt", "changed glob\n");
    repo.open().stash_push(None, false, &["[ab].txt"]).unwrap();
    assert_eq!(repo.read("[ab].txt"), "glob\n");
    assert_eq!(repo.read("a.txt"), "changed a\n");
}
