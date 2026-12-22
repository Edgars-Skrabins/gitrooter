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

fn conflicted_between(base: &str, ours: &str, theirs: &str) -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", base, "base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit_file("a.txt", theirs, "feature change");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_file("a.txt", ours, "main change");
    repo
}

const HEADING: &str = "License\n=======\nMIT, see file\n";

#[test]
fn heading_underlines_stay_on_their_side() {
    for style in ["merge", "diff3", "zdiff3"] {
        for (ours, theirs) in [(HEADING, "Apache\n"), ("Apache\n", HEADING)] {
            let repo = conflicted_between("base\n", ours, theirs);
            repo.git(&["config", "merge.conflictStyle", style]);
            let open = repo.open();
            open.merge("feature", false).unwrap_err();
            let file = open.conflict_file("a.txt").unwrap().unwrap();
            let conflicts: Vec<_> = file.conflicts().collect();
            assert_eq!(conflicts.len(), 1);
            assert_eq!(conflicts[0].ours, ours.as_bytes(), "{style}");
            assert_eq!(conflicts[0].theirs, theirs.as_bytes(), "{style}");
            assert_eq!(
                conflicts[0].original.as_deref(),
                Some(b"base\n".as_slice()),
                "{style}"
            );
        }
    }
}

#[test]
fn heading_underlines_on_both_sides_are_told_apart() {
    let theirs = "Terms\n=======\nApache, see file\n";
    let repo = conflicted_between("base\n", HEADING, theirs);
    let open = repo.open();
    open.merge("feature", false).unwrap_err();
    let file = open.conflict_file("a.txt").unwrap().unwrap();
    let ours: Vec<Vec<u8>> = file
        .conflicts()
        .map(|conflict| conflict.ours.clone())
        .collect();
    let theirs: Vec<Vec<u8>> = file
        .conflicts()
        .map(|conflict| conflict.theirs.clone())
        .collect();
    assert!(ours.concat().starts_with(b"License\n"));
    assert!(theirs.concat().starts_with(b"Terms\n"));
    open.resolve_conflicts(&file, &ours).unwrap();
    assert_eq!(repo.read("a.txt"), HEADING);
}

#[test]
fn conflicts_that_cannot_be_split_safely_are_not_offered() {
    let repo = conflicted_between("base\n", HEADING, "Apache\n");
    let open = repo.open();
    open.merge("feature", false).unwrap_err();
    let edited = repo.read("a.txt").replace("Apache", "Edited elsewhere");
    repo.write("a.txt", &edited);
    assert_eq!(open.conflict_file("a.txt").unwrap(), None);

    for ours in [
        "one\n>>>>>>> quoted\ntwo\n",
        "one\n<<<<<<< a\nx\n=======\ny\n>>>>>>> b\ntwo\n",
    ] {
        for (ours, theirs) in [(ours, "theirs\n"), ("ours\n", ours)] {
            let repo = conflicted_between("base\n", ours, theirs);
            let open = repo.open();
            open.merge("feature", false).unwrap_err();
            assert_eq!(open.conflict_file("a.txt").unwrap(), None, "{ours}{theirs}");
        }
    }
}

struct SubmoduleConflict {
    repo: TestRepo,
    ours: String,
    theirs: String,
}

fn conflicted_submodule(theirs_exists: bool) -> SubmoduleConflict {
    let repo = TestRepo::new();
    std::fs::create_dir_all(repo.path.join("lib")).unwrap();
    let inner = |args: &[&str]| repo.git(&[&["-C", "lib"], args].concat());
    inner(&["init", "-q", "-b", "main"]);
    inner(&["config", "user.name", "Test User"]);
    inner(&["config", "user.email", "test@example.com"]);
    let commit = |name: &str, start: Option<&str>| {
        if let Some(start) = start {
            inner(&["checkout", "-q", start]);
        }
        inner(&["commit", "-q", "--allow-empty", "-m", name]);
        inner(&["rev-parse", "HEAD"])
    };
    let base = commit("base", None);
    let ours = commit("ours", Some(&base));
    let theirs = commit("theirs", Some(&base));
    let point_to = |commit: &str, message: &str| {
        let entry = format!("160000,{commit},lib");
        repo.git(&["update-index", "--add", "--cacheinfo", &entry]);
        repo.git(&["commit", "-q", "-m", message]);
    };
    point_to(&base, "added lib");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    if theirs_exists {
        point_to(&theirs, "feature change");
    } else {
        repo.git(&["update-index", "--force-remove", "lib"]);
        repo.git(&["commit", "-q", "-m", "feature change"]);
    }
    repo.git(&["checkout", "-q", "-f", "main"]);
    inner(&["checkout", "-q", &ours]);
    point_to(&ours, "main change");
    let error = repo.open().merge("feature", false).unwrap_err();
    assert!(matches!(error, Error::Conflict { .. }), "{error:?}");
    SubmoduleConflict { repo, ours, theirs }
}

#[test]
fn submodules_are_resolved_to_the_chosen_commit() {
    for side in [ConflictSide::Ours, ConflictSide::Theirs] {
        let SubmoduleConflict { repo, ours, theirs } = conflicted_submodule(true);
        repo.open().resolve_with("lib", side).unwrap();
        assert_eq!(unmerged(&repo), "");
        let chosen = if side == ConflictSide::Ours {
            ours
        } else {
            theirs
        };
        assert_eq!(repo.git(&["rev-parse", ":lib"]), chosen);
    }
}

#[test]
fn submodules_missing_on_the_chosen_side_leave_the_index_only() {
    let SubmoduleConflict { repo, .. } = conflicted_submodule(false);
    repo.open()
        .resolve_with("lib", ConflictSide::Theirs)
        .unwrap();
    assert_eq!(repo.git(&["ls-files", "lib"]), "");
    assert!(repo.exists("lib/.git"));
}
