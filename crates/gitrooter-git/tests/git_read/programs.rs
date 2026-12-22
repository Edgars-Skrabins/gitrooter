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

#[test]
fn finds_settings_that_expose_the_connection() {
    let repo = TestRepo::new();
    for (key, value) in [
        ("http.proxy", "http://me:secret@proxy.example:3128"),
        ("http.https://github.com/.sslVerify", "false"),
        ("http.https://github.com.proxy", "http://other.example"),
        ("http.extraHeader", "Authorization: Basic c2VjcmV0LXRva2Vu"),
        ("remote.origin.proxy", "http://remote.example"),
        ("http.postBuffer", "1000"),
        ("http.version", "HTTP/1.1"),
    ] {
        repo.git(&["config", key, value]);
    }
    assert_eq!(
        repo.open().configured_programs().unwrap(),
        [
            "http.extraheader = Authorization: …",
            "http.https://github.com.proxy = http://other.example",
            "http.https://github.com/.sslverify = false",
            "http.proxy = http://proxy.example:3128",
            "remote.origin.proxy = http://remote.example",
        ]
    );
}

#[test]
fn connection_settings_of_the_user_are_not_asked_about() {
    let repo = TestRepo::new();
    repo.git(&["config", "--global", "http.proxy", "http://proxy.example"]);
    assert!(repo.open().configured_programs().unwrap().is_empty());
}
