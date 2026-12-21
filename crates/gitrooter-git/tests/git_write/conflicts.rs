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

#[test]
fn conflicts_know_the_lines_both_sides_started_from() {
    let repo = conflicted(Some("feature\n"));
    let file = repo.open().conflict_file("a.txt").unwrap().unwrap();
    let conflict = file.conflicts().next().unwrap();
    assert_eq!(conflict.ours, b"main\n");
    assert_eq!(conflict.theirs, b"feature\n");
    assert_eq!(conflict.original.as_deref(), Some(b"base\n".as_slice()));
    let leftovers = std::fs::read_dir(repo.path.join(".git"))
        .unwrap()
        .filter(|entry| {
            let name = entry.as_ref().unwrap().file_name();
            name.to_string_lossy().starts_with("gitrooter")
        })
        .count();
    assert_eq!(leftovers, 0);
}

#[test]
fn chosen_lines_replace_the_conflicts() {
    let repo = conflicted(Some("feature\n"));
    let open = repo.open();
    let file = open.conflict_file("a.txt").unwrap().unwrap();
    open.resolve_conflicts(&file, &[b"main\nfeature\n".to_vec()])
        .unwrap();
    assert_eq!(unmerged(&repo), "");
    assert_eq!(repo.read("a.txt"), "main\nfeature\n");
    open.continue_operation().unwrap();
    assert_eq!(repo.git(&["show", "HEAD:a.txt"]), "main\nfeature");
}

#[test]
fn a_file_that_changed_meanwhile_is_not_overwritten() {
    let repo = conflicted(Some("feature\n"));
    let open = repo.open();
    let file = open.conflict_file("a.txt").unwrap().unwrap();
    assert!(open.resolve_conflicts(&file, &[]).is_err());
    repo.write("a.txt", "edited elsewhere\n");
    let error = open
        .resolve_conflicts(&file, &[b"main\n".to_vec()])
        .unwrap_err();
    assert!(matches!(error, Error::DiffChanged { .. }), "{error:?}");
    assert_eq!(repo.read("a.txt"), "edited elsewhere\n");
    assert_eq!(open.conflict_file("a.txt").unwrap(), None);
}

#[test]
fn deleted_and_binary_files_have_no_conflicts_to_choose_from() {
    let deleted = conflicted(None);
    assert_eq!(deleted.open().conflict_file("a.txt").unwrap(), None);
    let binary = conflicted(Some("feature\0\n"));
    assert_eq!(binary.open().conflict_file("a.txt").unwrap(), None);
}
