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
    open.stash_push(Some("my work"), false, false, &none)
        .unwrap();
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
    open.stash_push(None, true, false, &["a.txt", "new.txt"])
        .unwrap();
    assert_eq!(repo.read("a.txt"), "a\n");
    assert_eq!(repo.read("b.txt"), "changed b\n");
    assert!(!repo.exists("new.txt"));
    open.stash_pop(0, &open.stashes().unwrap()[0].id).unwrap();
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
    open.stash_push(Some("older"), false, false, &none).unwrap();
    repo.write("a.txt", "newer\n");
    open.stash_push(Some("newer"), false, false, &none).unwrap();
    open.stash_apply(1, &open.stashes().unwrap()[1].id).unwrap();
    assert_eq!(repo.read("a.txt"), "older\n");
    assert_eq!(open.stashes().unwrap().len(), 2);
    repo.git(&["checkout", "--", "a.txt"]);
    open.stash_drop(1, &open.stashes().unwrap()[1].id).unwrap();
    let stashes = open.stashes().unwrap();
    assert_eq!(stashes.len(), 1);
    assert_eq!(stashes[0].message, "newer");
    open.stash_pop(0, &open.stashes().unwrap()[0].id).unwrap();
    assert_eq!(repo.read("a.txt"), "newer\n");
    assert!(open.stashes().unwrap().is_empty());
}

#[test]
fn reports_when_there_is_nothing_to_stash() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let none: [&str; 0] = [];
    let error = repo
        .open()
        .stash_push(None, false, false, &none)
        .unwrap_err();
    assert!(matches!(error, Error::NothingToCommit), "{error:?}");
}

#[test]
fn reports_conflicts_when_popping() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let open = repo.open();
    let none: [&str; 0] = [];
    repo.write("a.txt", "stashed\n");
    open.stash_push(None, false, false, &none).unwrap();
    repo.commit_file("a.txt", "committed\n", "second");
    let error = open
        .stash_pop(0, &open.stashes().unwrap()[0].id)
        .unwrap_err();
    assert!(
        matches!(&error, Error::StashConflict { paths } if paths == &["a.txt"]),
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
    open.stash_push(None, false, false, &none).unwrap();
    repo.write("a.txt", "local\n");
    let error = open
        .stash_apply(0, &open.stashes().unwrap()[0].id)
        .unwrap_err();
    assert!(matches!(error, Error::UncommittedChanges), "{error:?}");
}

#[test]
fn pushes_glob_like_paths_literally() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.commit_file("[ab].txt", "glob\n", "second");
    repo.write("a.txt", "changed a\n");
    repo.write("[ab].txt", "changed glob\n");
    repo.open()
        .stash_push(None, false, false, &["[ab].txt"])
        .unwrap();
    assert_eq!(repo.read("[ab].txt"), "glob\n");
    assert_eq!(repo.read("a.txt"), "changed a\n");
}

#[test]
fn refuses_stashes_that_moved_since_they_were_listed() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let open = repo.open();
    let none: [&str; 0] = [];
    repo.write("a.txt", "mine\n");
    open.stash_push(Some("mine"), false, false, &none).unwrap();
    let mine = open.stashes().unwrap().remove(0);
    repo.write("a.txt", "other agent\n");
    repo.git(&["stash", "push", "-q", "-m", "other agent"]);
    for error in [
        open.stash_apply(mine.index, &mine.id).unwrap_err(),
        open.stash_pop(mine.index, &mine.id).unwrap_err(),
        open.stash_drop(mine.index, &mine.id).unwrap_err(),
    ] {
        assert!(
            matches!(error, Error::StashChanged { index: 0 }),
            "{error:?}"
        );
    }
    assert_eq!(repo.read("a.txt"), "a\n");
    let stashes = open.stashes().unwrap();
    assert_eq!(stashes.len(), 2);
    assert_eq!(stashes[1].id, mine.id);
    open.stash_pop(1, &mine.id).unwrap();
    assert_eq!(repo.read("a.txt"), "mine\n");
    assert_eq!(open.stashes().unwrap().len(), 1);
    assert!(matches!(
        open.stash_drop(5, &mine.id).unwrap_err(),
        Error::StashChanged { index: 5 }
    ));
}

#[test]
fn keeps_staged_changes_in_the_index_when_asked() {
    let repo = with_changes();
    let open = repo.open();
    let none: [&str; 0] = [];
    repo.git(&["add", "a.txt"]);
    open.stash_push(Some("keep"), false, true, &none).unwrap();
    assert_eq!(repo.read("a.txt"), "changed a\n");
    assert_eq!(repo.staged("a.txt"), "changed a");
    assert_eq!(repo.read("b.txt"), "b\n");
    assert_eq!(open.stashes().unwrap()[0].message, "keep");
}

#[test]
fn creates_a_branch_from_a_stash() {
    let repo = with_changes();
    let open = repo.open();
    let none: [&str; 0] = [];
    let base = repo.head();
    open.stash_push(Some("work"), true, false, &none).unwrap();
    repo.commit_file("c.txt", "c\n", "third");
    let stash = open.stashes().unwrap().remove(0);
    open.stash_branch("from-stash", stash.index, &stash.id)
        .unwrap();
    assert_eq!(repo.git(&["branch", "--show-current"]), "from-stash");
    assert_eq!(repo.head(), base);
    assert_eq!(repo.read("a.txt"), "changed a\n");
    assert!(repo.exists("new.txt"));
    assert!(open.stashes().unwrap().is_empty());
}

#[test]
fn refuses_invalid_branch_names_and_moved_stashes_for_stash_branches() {
    let repo = with_changes();
    let open = repo.open();
    let none: [&str; 0] = [];
    open.stash_push(None, false, false, &none).unwrap();
    let stash = open.stashes().unwrap().remove(0);
    assert!(matches!(
        open.stash_branch("bad..name", stash.index, &stash.id),
        Err(Error::InvalidRefName { .. })
    ));
    assert!(matches!(
        open.stash_branch("good", 3, &stash.id),
        Err(Error::StashChanged { index: 3 })
    ));
    assert_eq!(open.stashes().unwrap().len(), 1);
}

#[test]
fn reports_a_stash_branch_that_was_created_without_all_changes() {
    let repo = with_changes();
    let open = repo.open();
    let none: [&str; 0] = [];
    open.stash_push(Some("work"), true, false, &none).unwrap();
    repo.write("new.txt", "in the way\n");
    let stash = open.stashes().unwrap().remove(0);
    let error = open
        .stash_branch("from-stash", stash.index, &stash.id)
        .unwrap_err();
    assert!(
        matches!(&error, Error::StashBranchIncomplete { branch, .. } if branch == "from-stash"),
        "{error:?}"
    );
    assert_eq!(repo.git(&["branch", "--show-current"]), "from-stash");
    assert_eq!(open.stashes().unwrap()[0].id, stash.id);
    let error = open
        .stash_branch("from-stash", stash.index, &stash.id)
        .unwrap_err();
    assert!(matches!(error, Error::GitFailed { .. }), "{error:?}");
}

#[test]
fn restores_a_stash_with_its_staged_changes() {
    let repo = with_changes();
    let open = repo.open();
    let none: [&str; 0] = [];
    repo.git(&["add", "a.txt"]);
    let before = repo.git(&["status", "--porcelain"]);
    let mine = open.stash_push(Some("mine"), true, false, &none).unwrap();
    repo.write("a.txt", "other agent\n");
    repo.git(&["stash", "push", "-q", "-m", "other agent"]);
    open.stash_restore(&mine).unwrap();
    assert_eq!(repo.git(&["status", "--porcelain"]), before);
    let left = open.stashes().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].message, "other agent");
    let error = open.stash_restore(&mine).unwrap_err();
    assert!(matches!(error, Error::StashChanged { .. }), "{error:?}");
}

#[test]
fn stash_diffs_include_untracked_files() {
    let repo = with_changes();
    let open = repo.open();
    let none: [&str; 0] = [];
    open.stash_push(None, true, false, &none).unwrap();
    let stash = open.stashes().unwrap().remove(0);
    let diff = open.stash_diff(&stash.id).unwrap();
    let paths: Vec<&str> = diff.files.iter().map(|file| file.path()).collect();
    assert_eq!(paths, ["a.txt", "b.txt", "new.txt"]);
    let tracked_only = TestRepo::new();
    tracked_only.commit_file("a.txt", "a\n", "first");
    tracked_only.write("a.txt", "b\n");
    let open = tracked_only.open();
    open.stash_push(None, false, false, &none).unwrap();
    let stash = open.stashes().unwrap().remove(0);
    let diff = open.stash_diff(&stash.id).unwrap();
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.files[0].additions, 1);
}

#[test]
fn removes_untracked_files_and_restores_them_when_popping() {
    let repo = with_changes();
    let open = repo.open();
    let none: [&str; 0] = [];
    repo.git(&["add", "a.txt"]);
    open.stash_push(None, true, true, &none).unwrap();
    assert!(!repo.exists("new.txt"));
    assert_eq!(repo.git(&["status", "--porcelain"]), "M  a.txt");
    repo.git(&["reset", "-q", "--hard"]);
    open.stash_pop(0, &open.stashes().unwrap()[0].id).unwrap();
    assert_eq!(repo.read("new.txt"), "new\n");
    assert_eq!(repo.read("b.txt"), "changed b\n");
}
