use std::fs;

use crate::support::TestRepo;

#[test]
fn ordinary_repositories_configure_no_programs() {
    let repo = TestRepo::new();
    repo.git(&["commit", "-q", "--allow-empty", "-m", "first"]);
    assert!(repo.open().configured_programs().unwrap().is_empty());
    assert!(
        TestRepo::bare()
            .open()
            .configured_programs()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn finds_programs_without_running_them() {
    let repo = TestRepo::new();
    let ran = repo.path.join("ran.txt");
    fs::write(repo.path.join("monitor.sh"), "echo ran >> ran.txt\n").unwrap();
    repo.git(&["config", "core.fsmonitor", "sh ./monitor.sh"]);
    fs::write(repo.path.join("more.cfg"), "[diff]\n\texternal = shown\n").unwrap();
    repo.git(&["config", "include.path", "../more.cfg"]);
    let hook = repo
        .path
        .join(".git")
        .join("hooks")
        .join("reference-transaction");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(hook, "#!/bin/sh\n").unwrap();
    assert_eq!(
        repo.open().configured_programs().unwrap(),
        [
            "core.fsmonitor = sh ./monitor.sh",
            "diff.external = shown",
            "reference-transaction hook",
        ]
    );
    assert!(!ran.exists());
}

#[test]
fn finds_programs_of_worktrees_and_submodules() {
    let repo = TestRepo::new();
    repo.git(&["commit", "-q", "--allow-empty", "-m", "first"]);
    let inner = repo.path.join("inner");
    fs::create_dir_all(&inner).unwrap();
    repo.git_in(&inner, &["init", "-q", "-b", "main"]);
    repo.git_in(&inner, &["config", "user.name", "Test User"]);
    repo.git_in(&inner, &["config", "user.email", "test@example.com"]);
    repo.git_in(&inner, &["commit", "-q", "--allow-empty", "-m", "inner"]);
    repo.git(&["add", "inner"]);
    repo.git(&["commit", "-q", "-m", "added inner"]);
    let linked = repo.sibling("linked");
    repo.git(&["worktree", "add", "-q", linked.to_str().unwrap()]);
    assert!(repo.open().configured_programs().unwrap().is_empty());

    repo.git_in(&inner, &["config", "core.fsmonitor", "from the submodule"]);
    repo.git(&["config", "extensions.worktreeConfig", "true"]);
    repo.git_in(
        &linked,
        &["config", "--worktree", "diff.external", "from the worktree"],
    );
    assert_eq!(
        repo.open().configured_programs().unwrap(),
        [
            "core.fsmonitor = from the submodule",
            "diff.external = from the worktree",
        ]
    );
}
