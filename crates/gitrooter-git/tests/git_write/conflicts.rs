use gitrooter_git::{ConflictSide, Error};

use crate::support::TestRepo;

fn conflicted(theirs: Option<&str>) -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "base\n", "base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    match theirs {
        Some(contents) => repo.write("a.txt", contents),
        None => std::fs::remove_file(repo.path.join("a.txt")).unwrap(),
    }
    repo.commit("feature change");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_file("a.txt", "main\n", "main change");
    let error = repo.open().merge("feature", false).unwrap_err();
    assert!(matches!(error, Error::Conflict { .. }), "{error:?}");
    repo
}

fn unmerged(repo: &TestRepo) -> String {
    repo.git(&["diff", "--name-only", "--diff-filter=U"])
}

#[test]
fn resolves_with_our_version() {
    let repo = conflicted(Some("feature\n"));
    repo.open()
        .resolve_with("a.txt", ConflictSide::Ours)
        .unwrap();
    assert_eq!(unmerged(&repo), "");
    assert_eq!(repo.read("a.txt"), "main\n");
    assert_eq!(repo.staged("a.txt"), "main");
}

#[test]
fn resolves_with_their_version() {
    let repo = conflicted(Some("feature\n"));
    repo.open()
        .resolve_with("a.txt", ConflictSide::Theirs)
        .unwrap();
    assert_eq!(unmerged(&repo), "");
    assert_eq!(repo.read("a.txt"), "feature\n");
    assert_eq!(repo.staged("a.txt"), "feature");
}

#[test]
fn resolves_with_a_deleted_side() {
    let repo = conflicted(None);
    let open = repo.open();
    open.resolve_with("a.txt", ConflictSide::Theirs).unwrap();
    assert_eq!(unmerged(&repo), "");
    assert!(!repo.exists("a.txt"));
    open.continue_operation().unwrap();
    assert!(
        !repo
            .git(&["ls-tree", "--name-only", "HEAD"])
            .contains("a.txt")
    );
}

#[test]
fn finds_leftover_conflict_markers() {
    let repo = conflicted(Some("feature\n"));
    let open = repo.open();
    assert!(open.has_conflict_markers("a.txt").unwrap());
    repo.write("a.txt", "title\n=======\nboth\n");
    assert!(!open.has_conflict_markers("a.txt").unwrap());
    std::fs::remove_file(repo.path.join("a.txt")).unwrap();
    assert!(!open.has_conflict_markers("a.txt").unwrap());
}

#[test]
fn marks_manual_resolutions() {
    let repo = conflicted(Some("feature\n"));
    repo.write("a.txt", "both\n");
    let open = repo.open();
    open.mark_resolved("a.txt").unwrap();
    assert_eq!(unmerged(&repo), "");
    assert_eq!(repo.staged("a.txt"), "both");
    open.continue_operation().unwrap();
    assert_eq!(repo.git(&["show", "HEAD:a.txt"]), "both");
}
