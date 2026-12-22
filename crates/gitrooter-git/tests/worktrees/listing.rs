use std::path::Path;

use gitrooter_git::{Head, Repository, Worktree, WorktreeState};

use crate::fixtures::{find, text, write};
use crate::support::{TestRepo, same_path};

struct Layout {
    repo: TestRepo,
    main_commit: String,
    feature: std::path::PathBuf,
    feature_commit: String,
    detached: std::path::PathBuf,
}

fn layout() -> Layout {
    let repo = TestRepo::new();
    let main_commit = repo.commit_file("a.txt", "a\n", "first commit");
    let feature = repo.add_worktree("feature", &["-b", "feature"]);
    write(&feature, "f.txt", "f\n");
    repo.git_in(&feature, &["add", "f.txt"]);
    repo.git_in(&feature, &["commit", "-q", "-m", "feature work"]);
    let feature_commit = repo.git_in(&feature, &["rev-parse", "HEAD"]);
    let detached = repo.add_worktree("detached", &["--detach"]);
    let locked = repo.add_worktree("locked", &["-b", "locked"]);
    repo.git(&[
        "worktree",
        "lock",
        "--reason",
        "agent is busy",
        &text(&locked),
    ]);
    let quiet = repo.add_worktree("locked-quietly", &["-b", "quiet"]);
    repo.git(&["worktree", "lock", &text(&quiet)]);
    repo.add_worktree("orphan", &["--orphan", "-b", "orphan"]);
    Layout {
        repo,
        main_commit,
        feature,
        feature_commit,
        detached,
    }
}

fn commit_time(repo: &TestRepo, dir: &Path) -> i64 {
    repo.git_in(dir, &["log", "-1", "--format=%ct"])
        .parse()
        .unwrap()
}

fn without_current(worktrees: Vec<Worktree>) -> Vec<Worktree> {
    worktrees
        .into_iter()
        .map(|worktree| Worktree {
            is_current: false,
            ..worktree
        })
        .collect()
}

#[test]
fn lists_the_main_and_every_linked_worktree() {
    let layout = layout();
    let worktrees = layout.repo.open().worktrees().unwrap();
    assert_eq!(worktrees.len(), 6);
    assert!(worktrees[0].is_main);
    assert!(same_path(&worktrees[0].path, &layout.repo.path));
    assert_eq!(
        worktrees.iter().filter(|worktree| worktree.is_main).count(),
        1
    );
    assert!(worktrees.iter().all(|worktree| !worktree.is_bare));
    assert!(worktrees.iter().all(|worktree| !worktree.is_prunable));
    assert!(
        worktrees
            .iter()
            .all(|worktree| worktree.state == WorktreeState::Ok)
    );

    let main = find(&worktrees, "repo");
    assert!(main.is_current);
    assert_eq!(main.head, Some(Head::Branch("main".to_owned())));
    let commit = main.head_commit.as_ref().unwrap();
    assert_eq!(commit.id.as_str(), layout.main_commit);
    assert_eq!(commit.subject, "first commit");
    assert_eq!(
        commit.time.seconds,
        commit_time(&layout.repo, &layout.repo.path)
    );
    assert_eq!(main.last_modified, Some(commit.time));

    let feature = find(&worktrees, "feature");
    assert!(!feature.is_main);
    assert!(!feature.is_current);
    assert!(same_path(&feature.path, &layout.feature));
    assert_eq!(feature.head, Some(Head::Branch("feature".to_owned())));
    let commit = feature.head_commit.as_ref().unwrap();
    assert_eq!(commit.id.as_str(), layout.feature_commit);
    assert_eq!(commit.subject, "feature work");
    assert!(!feature.is_locked);

    let detached = find(&worktrees, "detached");
    assert!(same_path(&detached.path, &layout.detached));
    assert_eq!(
        detached.head,
        Some(Head::Detached(layout.main_commit.parse().unwrap()))
    );

    let locked = find(&worktrees, "locked");
    assert!(locked.is_locked);
    assert_eq!(locked.lock_reason.as_deref(), Some("agent is busy"));
    let quiet = find(&worktrees, "locked-quietly");
    assert!(quiet.is_locked);
    assert_eq!(quiet.lock_reason, None);
    assert_eq!(quiet.head, Some(Head::Branch("quiet".to_owned())));

    let orphan = find(&worktrees, "orphan");
    assert_eq!(orphan.head, Some(Head::Unborn("orphan".to_owned())));
    assert_eq!(orphan.head_commit, None);
    assert_eq!(orphan.last_modified, None);
}

#[test]
fn lists_the_same_worktrees_from_any_worktree() {
    let layout = layout();
    let from_main = layout.repo.open().worktrees().unwrap();
    let from_feature = Repository::open(&layout.feature)
        .unwrap()
        .worktrees()
        .unwrap();
    let nested = layout.detached.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    let from_subdirectory = Repository::open(&nested).unwrap().worktrees().unwrap();
    assert!(find(&from_feature, "feature").is_current);
    assert!(!find(&from_feature, "repo").is_current);
    assert_eq!(
        from_feature
            .iter()
            .filter(|worktree| worktree.is_current)
            .count(),
        1
    );
    assert!(find(&from_subdirectory, "detached").is_current);
    let expected = without_current(from_main);
    assert_eq!(without_current(from_feature), expected);
    assert_eq!(without_current(from_subdirectory), expected);
}

#[test]
fn lists_the_worktrees_of_a_bare_repository() {
    let source = TestRepo::new();
    let commit = source.commit_file("a.txt", "a\n", "first");
    let bare = source.sibling("bare.git");
    source.git(&["clone", "-q", "--bare", &text(&source.path), &text(&bare)]);
    let linked = source.sibling("linked");
    source.git_in(
        &bare,
        &["worktree", "add", "-q", "-b", "agent", &text(&linked)],
    );
    let from_bare = Repository::open(&bare).unwrap().worktrees().unwrap();
    assert_eq!(from_bare.len(), 2);
    let main = &from_bare[0];
    assert!(main.is_main);
    assert!(main.is_bare);
    assert!(!main.is_current);
    assert_eq!(main.state, WorktreeState::Ok);
    assert_eq!(main.head, Some(Head::Branch("main".to_owned())));
    assert_eq!(main.head_commit.as_ref().unwrap().id.as_str(), commit);
    let agent = find(&from_bare, "linked");
    assert_eq!(agent.head, Some(Head::Branch("agent".to_owned())));
    let from_linked = Repository::open(&linked).unwrap().worktrees().unwrap();
    assert!(find(&from_linked, "linked").is_current);
    assert_eq!(without_current(from_linked), without_current(from_bare));
}

#[test]
fn broken_worktrees_do_not_hide_the_others() {
    const MISSING: &str = "1234567890123456789012345678901234567890";
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first commit");
    for name in ["empty", "gone", "healthy"] {
        repo.add_worktree(name, &["-b", name]);
    }
    let admin = repo.path.join(".git").join("worktrees");
    std::fs::write(admin.join("empty").join("HEAD"), "").unwrap();
    std::fs::write(admin.join("gone").join("HEAD"), MISSING).unwrap();
    let worktrees = repo.open().worktrees().unwrap();
    assert_eq!(worktrees.len(), 4);
    let empty = find(&worktrees, "empty");
    assert_eq!(empty.head, None);
    assert_eq!(empty.problem.as_deref(), Some("HEAD cannot be read"));
    let gone = find(&worktrees, "gone");
    assert_eq!(gone.head, Some(Head::Detached(MISSING.parse().unwrap())));
    assert_eq!(gone.head_commit, None);
    assert_eq!(gone.problem.as_deref(), Some("Commit 1234567 is missing"));
    let healthy = find(&worktrees, "healthy");
    assert_eq!(healthy.head, Some(Head::Branch("healthy".to_owned())));
    assert_eq!(healthy.problem, None);
    assert!(healthy.head_commit.is_some());
}
