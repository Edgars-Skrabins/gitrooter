use gitrooter_git::Error;

use crate::support::TestRepo;

#[test]
fn commits_staged_changes() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    repo.write("a.txt", "b\n");
    repo.write("other.txt", "unstaged\n");
    let open = repo.open();
    open.stage_paths(&["a.txt"]).unwrap();
    let id = open.commit("second\n\nbody line", false, false).unwrap();
    assert_eq!(id.as_str(), repo.head());
    assert_eq!(repo.parents("HEAD"), [first]);
    assert_eq!(
        repo.git(&["log", "-1", "--format=%B"]),
        "second\n\nbody line"
    );
    assert_eq!(repo.git(&["show", "HEAD:a.txt"]), "b");
    assert!(
        !repo
            .git(&["ls-tree", "--name-only", "HEAD"])
            .contains("other.txt")
    );
}

#[test]
fn creates_the_first_commit() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    let open = repo.open();
    open.stage_all().unwrap();
    let id = open.commit("initial", false, false).unwrap();
    assert_eq!(id.as_str(), repo.head());
    assert!(repo.parents("HEAD").is_empty());
}

#[test]
fn amends_the_last_commit() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    let second = repo.commit_file("a.txt", "b\n", "second");
    repo.write("b.txt", "added\n");
    let open = repo.open();
    open.stage_all().unwrap();
    let id = open.commit("second, amended", true, false).unwrap();
    assert_ne!(id.as_str(), second);
    assert_eq!(repo.parents("HEAD"), [first]);
    assert_eq!(repo.subject("HEAD"), "second, amended");
    assert_eq!(repo.git(&["show", "HEAD:b.txt"]), "added");
}

#[test]
fn signs_off_commits() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    let open = repo.open();
    open.stage_all().unwrap();
    open.commit("signed", false, true).unwrap();
    assert!(
        repo.git(&["log", "-1", "--format=%B"])
            .ends_with("Signed-off-by: Test User <test@example.com>")
    );
}

#[test]
fn reports_nothing_to_commit() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    repo.write("a.txt", "unstaged\n");
    let error = repo.open().commit("empty", false, false).unwrap_err();
    assert!(matches!(error, Error::NothingToCommit), "{error:?}");
    assert_eq!(repo.head(), first);
}

#[test]
fn keeps_lines_starting_with_a_hash() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    let open = repo.open();
    open.stage_all().unwrap();
    open.commit("#42 fix crash\n\n#43 also related\n\n", false, false)
        .unwrap();
    assert_eq!(
        repo.git(&["log", "-1", "--format=%B"]),
        "#42 fix crash\n\n#43 also related"
    );
}

#[test]
fn amends_the_expected_commit() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    repo.commit_file("a.txt", "b\n", "second");
    let expected = repo.id("HEAD");
    let id = repo
        .open()
        .commit_amend_expecting(&expected, "second, amended", false)
        .unwrap();
    assert_eq!(id.as_str(), repo.head());
    assert_eq!(repo.parents("HEAD"), [first]);
    assert_eq!(repo.subject("HEAD"), "second, amended");
}

#[test]
fn refuses_to_amend_a_commit_made_in_between() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "mine");
    let expected = repo.id("HEAD");
    let agent = repo.commit_file("b.txt", "b\n", "made by an agent");
    repo.write("c.txt", "c\n");
    let open = repo.open();
    open.stage_all().unwrap();
    let error = open
        .commit_amend_expecting(&expected, "mine, amended", false)
        .unwrap_err();
    assert!(matches!(error, Error::HeadMoved { .. }), "{error:?}");
    assert_eq!(repo.head(), agent);
    assert_eq!(repo.subject("HEAD"), "made by an agent");
}
