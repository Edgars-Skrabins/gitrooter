use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gitrooter_git::{
    ChangeKind, Diff, DiffLineKind, Error, FileDiff, WorktreeDiff, WorktreeDiffMode,
};

use crate::fixtures::write;
use crate::support::TestRepo;

fn find<'a>(diff: &'a Diff, path: &str) -> &'a FileDiff {
    diff.files
        .iter()
        .find(|file| file.path() == path)
        .unwrap_or_else(|| panic!("{path} missing"))
}

fn against(base_branch: &str) -> WorktreeDiffMode {
    WorktreeDiffMode::Against {
        base_branch: base_branch.to_owned(),
    }
}

fn numstat(diff: &Diff) -> Vec<String> {
    let mut lines: Vec<String> = diff
        .files
        .iter()
        .map(|file| format!("{}\t{}\t{}", file.additions, file.deletions, file.path()))
        .collect();
    lines.sort();
    lines
}

fn git_numstat(repo: &TestRepo, dir: &Path, args: &[&str]) -> Vec<String> {
    let mut full = vec!["diff", "--numstat", "--no-renames"];
    full.extend_from_slice(args);
    let output = repo.git_in(dir, &full);
    let mut lines: Vec<String> = output.lines().map(str::to_owned).collect();
    lines.sort();
    lines
}

fn index_file(repo: &TestRepo, name: &str) -> Vec<u8> {
    std::fs::read(repo.path.join(".git/worktrees").join(name).join("index")).unwrap()
}

#[test]
fn shows_uncommitted_changes_with_untracked_files_as_added() {
    let repo = TestRepo::new();
    repo.write("staged.txt", "one\n");
    repo.write("unstaged.txt", "one\n");
    repo.write("deleted.txt", "gone\n");
    repo.commit("first");
    let agent = repo.add_worktree("agent", &["-b", "agent"]);
    write(&agent, "staged.txt", "one\ntwo\n");
    write(&agent, "added.txt", "added\n");
    repo.git_in(&agent, &["add", "staged.txt", "added.txt"]);
    write(&agent, "unstaged.txt", "ONE\n");
    write(&agent, "untracked.txt", "u1\nu2\nu3\n");
    write(&agent, "dir/nested.txt", "n\n");
    write(&agent, ".gitignore", "ignored.txt\n");
    write(&agent, "ignored.txt", "secret\n");
    std::fs::remove_file(agent.join("deleted.txt")).unwrap();
    let status_before = repo.git_in(&agent, &["status", "--porcelain"]);
    let index_before = index_file(&repo, "agent");

    let diff = repo
        .open()
        .worktree_diff(&agent, &WorktreeDiffMode::Uncommitted)
        .unwrap()
        .diff;

    assert_eq!(index_file(&repo, "agent"), index_before);
    assert_eq!(
        repo.git_in(&agent, &["status", "--porcelain"]),
        status_before
    );
    assert_eq!(diff.files.len(), 7);
    assert_eq!(find(&diff, "staged.txt").status, ChangeKind::Modified);
    assert_eq!(find(&diff, "unstaged.txt").status, ChangeKind::Modified);
    assert_eq!(find(&diff, "added.txt").status, ChangeKind::Added);
    assert_eq!(find(&diff, "deleted.txt").status, ChangeKind::Deleted);
    assert_eq!(find(&diff, ".gitignore").status, ChangeKind::Added);
    assert_eq!(find(&diff, "dir/nested.txt").status, ChangeKind::Added);
    let untracked = find(&diff, "untracked.txt");
    assert_eq!(untracked.status, ChangeKind::Added);
    assert_eq!(untracked.old_path, None);
    assert_eq!((untracked.additions, untracked.deletions), (3, 0));
    let lines: Vec<(DiffLineKind, Option<usize>, &str)> = untracked.hunks[0]
        .lines
        .iter()
        .map(|line| (line.kind, line.new_line, line.text.as_str()))
        .collect();
    assert_eq!(
        lines,
        vec![
            (DiffLineKind::Added, Some(1), "u1"),
            (DiffLineKind::Added, Some(2), "u2"),
            (DiffLineKind::Added, Some(3), "u3"),
        ]
    );
    assert!(diff.files.iter().all(|file| file.path() != "ignored.txt"));

    repo.git_in(&agent, &["add", "--intent-to-add", "--", "."]);
    assert_eq!(numstat(&diff), git_numstat(&repo, &agent, &["HEAD"]));
}

#[test]
fn diffs_against_the_merge_base_of_a_base_branch() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "one\n", "first");
    let agent = repo.add_worktree("agent", &["-b", "agent"]);
    repo.commit_file("main-only.txt", "main\n", "main moves on");
    write(&agent, "committed.txt", "c\n");
    repo.git_in(&agent, &["add", "committed.txt"]);
    repo.git_in(&agent, &["commit", "-q", "-m", "agent work"]);
    write(&agent, "a.txt", "one\nmore\n");
    write(&agent, "untracked.txt", "u\n");
    let index_before = index_file(&repo, "agent");

    let diff = repo
        .open()
        .worktree_diff(&agent, &against("main"))
        .unwrap()
        .diff;

    assert_eq!(index_file(&repo, "agent"), index_before);
    assert_eq!(diff.files.len(), 3);
    assert_eq!(find(&diff, "committed.txt").status, ChangeKind::Added);
    assert_eq!(find(&diff, "a.txt").status, ChangeKind::Modified);
    assert_eq!(find(&diff, "untracked.txt").status, ChangeKind::Added);
    assert!(diff.files.iter().all(|file| file.path() != "main-only.txt"));

    let uncommitted = repo
        .open()
        .worktree_diff(&agent, &WorktreeDiffMode::Uncommitted)
        .unwrap()
        .diff;
    assert_eq!(uncommitted.files.len(), 2);

    repo.git_in(&agent, &["add", "--intent-to-add", "--", "."]);
    assert_eq!(
        numstat(&diff),
        git_numstat(&repo, &agent, &["--merge-base", "main"])
    );
}

#[test]
fn diffs_an_unborn_worktree_against_the_empty_tree() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let orphan = repo.add_worktree("orphan", &["--orphan", "-b", "orphan"]);
    write(&orphan, "new.txt", "n1\nn2\n");
    let diff = repo
        .open()
        .worktree_diff(&orphan, &WorktreeDiffMode::Uncommitted)
        .unwrap()
        .diff;
    assert_eq!(diff.files.len(), 1);
    let file = find(&diff, "new.txt");
    assert_eq!(file.status, ChangeKind::Added);
    assert_eq!(file.additions, 2);
}

#[test]
fn returns_an_empty_diff_for_a_clean_worktree() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let agent = repo.add_worktree("agent", &["-b", "agent"]);
    let opened = repo.open();
    assert!(
        opened
            .worktree_diff(&agent, &WorktreeDiffMode::Uncommitted)
            .unwrap()
            .diff
            .files
            .is_empty()
    );
    assert!(
        opened
            .worktree_diff(&agent, &against("main"))
            .unwrap()
            .diff
            .files
            .is_empty()
    );
    assert!(
        opened
            .worktree_diff(&repo.path, &WorktreeDiffMode::Uncommitted)
            .unwrap()
            .diff
            .files
            .is_empty()
    );
}

#[test]
fn rejects_unknown_paths_and_base_branches() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let other = TestRepo::new();
    other.commit_file("a.txt", "a\n", "first");
    let opened = repo.open();
    assert!(matches!(
        opened.worktree_diff(&other.path, &WorktreeDiffMode::Uncommitted),
        Err(Error::NotAWorktree { .. })
    ));
    assert!(matches!(
        opened.worktree_diff(&repo.path, &against("no-such-branch")),
        Err(Error::GitFailed { .. })
    ));
}

#[test]
fn keeps_its_temporary_index_private_and_removes_it() {
    let repo = TestRepo::new();
    repo.write("a.txt", "one\n");
    repo.commit("first");
    let path = repo.add_worktree("agent", &["-b", "agent"]);
    write(&path, "a.txt", "two\n");
    write(&path, "new.txt", "new\n");
    let planted: Vec<_> = (0..256)
        .map(|index| {
            std::env::temp_dir().join(format!("gitrooter-index-{}-{index}", std::process::id()))
        })
        .collect();
    for file in &planted {
        std::fs::write(file, "planted").unwrap();
    }
    let opened = repo.open();
    let diff = opened
        .worktree_diff(&path, &WorktreeDiffMode::Uncommitted)
        .unwrap()
        .diff;
    let survived = planted
        .iter()
        .filter(|file| std::fs::read_to_string(file).ok().as_deref() == Some("planted"))
        .count();
    for file in &planted {
        std::fs::remove_file(file).ok();
    }
    assert_eq!(survived, planted.len());
    assert_eq!(find(&diff, "new.txt").status, ChangeKind::Added);
    let admin = repo.path.join(".git/worktrees/agent");
    let leftovers: Vec<String> = std::fs::read_dir(&admin)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("gitrooter-index"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

fn uncommitted(repo: &TestRepo, path: &Path) -> WorktreeDiff {
    repo.open()
        .worktree_diff(path, &WorktreeDiffMode::Uncommitted)
        .unwrap()
}

fn skipped_paths(diff: &WorktreeDiff) -> Vec<&str> {
    diff.skipped.iter().map(|file| file.path.as_str()).collect()
}

#[test]
fn skips_nested_repositories_without_commits() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let agent = repo.add_worktree("agent", &["-b", "agent"]);
    write(&agent, "a.txt", "changed\n");
    write(&agent, "nested/inner.txt", "inner\n");
    repo.git_in(&agent.join("nested"), &["init", "-q"]);
    for index in 0..9 {
        write(&agent, &format!("new-{index}.txt"), "new\n");
    }
    let diff = uncommitted(&repo, &agent);
    assert_eq!(diff.diff.files.len(), 10);
    assert_eq!(skipped_paths(&diff), ["nested/"]);
    assert!(
        diff.skipped[0].reason.contains("commit"),
        "{:?}",
        diff.skipped
    );
}

#[cfg(windows)]
#[test]
fn skips_files_with_reserved_windows_names() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let agent = repo.add_worktree("agent", &["-b", "agent"]);
    write(&agent, "new.txt", "new\n");
    let reserved = std::fs::canonicalize(&agent).unwrap().join("nul");
    std::fs::write(&reserved, "output\n").unwrap();
    let diff = uncommitted(&repo, &agent);
    std::fs::remove_file(&reserved).unwrap();
    assert_eq!(diff.diff.files.len(), 1);
    assert_eq!(diff.diff.files[0].path(), "new.txt");
    assert_eq!(skipped_paths(&diff), ["nul"]);
}

#[cfg(windows)]
#[test]
fn skips_files_another_process_keeps_locked() {
    use std::os::windows::fs::OpenOptionsExt;

    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let agent = repo.add_worktree("agent", &["-b", "agent"]);
    write(&agent, "new.txt", "new\n");
    write(&agent, "locked.tmp", "locked\n");
    let locked = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(agent.join("locked.tmp"))
        .unwrap();
    let diff = uncommitted(&repo, &agent);
    drop(locked);
    assert_eq!(diff.diff.files.len(), 1);
    assert_eq!(diff.diff.files[0].path(), "new.txt");
    assert_eq!(skipped_paths(&diff), ["locked.tmp"]);
}

#[test]
fn survives_files_that_vanish_while_diffing() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let agent = repo.add_worktree("agent", &["-b", "agent"]);
    write(&agent, "kept.txt", "kept\n");
    let running = Arc::new(AtomicBool::new(true));
    let churn = {
        let running = Arc::clone(&running);
        let agent = agent.clone();
        std::thread::spawn(move || {
            let mut turn = 0;
            while running.load(Ordering::Relaxed) {
                let path = agent.join(format!("temp-{}.tmp", turn % 5));
                let _ = std::fs::write(&path, "temporary\n");
                std::thread::sleep(Duration::from_millis(3));
                let _ = std::fs::remove_file(&path);
                turn += 1;
            }
        })
    };
    let results: Vec<_> = (0..12)
        .map(|_| {
            repo.open()
                .worktree_diff(&agent, &WorktreeDiffMode::Uncommitted)
        })
        .collect();
    running.store(false, Ordering::Relaxed);
    churn.join().unwrap();
    for result in results {
        let diff = result.unwrap().diff;
        assert_eq!(find(&diff, "kept.txt").status, ChangeKind::Added);
    }
}

#[test]
fn hooks_do_not_run_while_a_diff_is_made() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let ran = repo.path.join(".git").join("ran");
    let hooks = repo.path.join(".git").join("own-hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let hook = hooks.join("post-index-change");
    std::fs::write(&hook, "#!/bin/sh\ntouch .git/ran\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    repo.git(&["config", "core.hooksPath", ".git/own-hooks"]);
    write(&repo.path, "new.txt", "new\n");
    let open = repo.open();
    open.untracked_diff("new.txt").unwrap();
    assert!(!ran.exists());
    open.worktree_diff(&repo.path, &WorktreeDiffMode::Uncommitted)
        .unwrap();
    assert!(!ran.exists());
    repo.git(&["add", "new.txt"]);
    assert!(ran.exists());
}
