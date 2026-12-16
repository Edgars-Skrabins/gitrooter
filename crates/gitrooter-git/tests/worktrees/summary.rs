use std::time::UNIX_EPOCH;

use gitrooter_git::{Error, Operation, Repository};

use crate::fixtures::{find, text, write};
use crate::support::TestRepo;

#[test]
fn counts_changes_in_a_linked_worktree() {
    let repo = TestRepo::new();
    repo.write("staged.txt", "a\n");
    repo.write("unstaged.txt", "a\n");
    repo.write("both.txt", "a\n");
    repo.commit("first");
    let agent = repo.add_worktree("agent", &["-b", "agent"]);
    write(&agent, "staged.txt", "b\n");
    write(&agent, "both.txt", "b\n");
    write(&agent, "added.txt", "new\n");
    repo.git_in(&agent, &["add", "staged.txt", "both.txt", "added.txt"]);
    write(&agent, "both.txt", "c\n");
    write(&agent, "unstaged.txt", "b\n");
    write(&agent, "untracked.txt", "u\n");
    write(&agent, "dir/untracked.txt", "u\n");
    let summary = repo.open().worktree_summary(&agent, None).unwrap();
    assert_eq!(summary.staged, 3);
    assert_eq!(summary.unstaged, 2);
    assert_eq!(summary.untracked, 2);
    assert_eq!(summary.conflicted, 0);
    assert_eq!(summary.operation, Operation::None);
    assert_eq!(summary.upstream, None);
    assert_eq!(summary.base_branch, None);
    assert_eq!((summary.base_ahead, summary.base_behind), (0, 0));
    let main = repo.open().worktree_summary(&repo.path, None).unwrap();
    assert_eq!(
        (main.staged, main.unstaged, main.untracked, main.conflicted),
        (0, 0, 0, 0)
    );
}

#[test]
fn reports_conflicts_and_the_operation_in_progress() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "base\n", "base");
    let agent = repo.add_worktree("agent", &["-b", "agent"]);
    write(&agent, "a.txt", "agent\n");
    repo.git_in(&agent, &["commit", "-q", "-am", "agent"]);
    repo.commit_file("a.txt", "main\n", "main");
    repo.git_allow_failure(&["merge", "agent"]);
    let from_agent = Repository::open(&agent).unwrap();
    let summary = from_agent.worktree_summary(&repo.path, None).unwrap();
    assert_eq!(summary.conflicted, 1);
    assert_eq!(summary.staged, 0);
    assert_eq!(summary.unstaged, 0);
    assert_eq!(summary.operation, Operation::Merge);
    let agent_summary = from_agent.worktree_summary(&agent, None).unwrap();
    assert_eq!(agent_summary.operation, Operation::None);
    assert_eq!(agent_summary.conflicted, 0);
}

#[test]
fn compares_against_the_upstream_and_a_base_branch() {
    let repo = TestRepo::new();
    let origin = TestRepo::bare();
    repo.git(&["remote", "add", "origin", &text(&origin.path)]);
    repo.commit_file("a.txt", "a\n", "first");
    let agent = repo.add_worktree("agent", &["-b", "agent"]);
    write(&agent, "b.txt", "b\n");
    repo.git_in(&agent, &["add", "b.txt"]);
    repo.git_in(&agent, &["commit", "-q", "-m", "agent one"]);
    repo.git_in(&agent, &["push", "-q", "-u", "origin", "agent"]);
    write(&agent, "c.txt", "c\n");
    repo.git_in(&agent, &["add", "c.txt"]);
    repo.git_in(&agent, &["commit", "-q", "-m", "agent two"]);
    repo.commit_file("main.txt", "m\n", "main moves on");
    let from_agent = Repository::open(&agent).unwrap();
    let base = from_agent.default_branch().unwrap().unwrap();
    assert_eq!(base, "main");
    let summary = from_agent.worktree_summary(&agent, Some(&base)).unwrap();
    assert_eq!(summary.upstream.as_deref(), Some("origin/agent"));
    assert_eq!((summary.ahead, summary.behind), (1, 0));
    assert_eq!(summary.base_branch.as_deref(), Some("main"));
    assert_eq!((summary.base_ahead, summary.base_behind), (2, 1));
    let main = from_agent
        .worktree_summary(&repo.path, Some("agent"))
        .unwrap();
    assert_eq!((main.base_ahead, main.base_behind), (1, 2));
}

#[test]
fn reports_the_newest_change_as_last_modified() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let agent = repo.add_worktree("agent", &["-b", "agent"]);
    let opened = repo.open();
    let commit_time = find(&opened.worktrees().unwrap(), "agent")
        .head_commit
        .as_ref()
        .unwrap()
        .time;
    let clean = opened.worktree_summary(&agent, None).unwrap();
    assert_eq!(clean.last_modified, Some(commit_time));
    write(&agent, "a.txt", "changed\n");
    write(&agent, "new.txt", "new\n");
    let newest = [agent.join("a.txt"), agent.join("new.txt")]
        .iter()
        .map(|path| {
            std::fs::metadata(path)
                .unwrap()
                .modified()
                .unwrap()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64
        })
        .max()
        .unwrap();
    let dirty = opened.worktree_summary(&agent, None).unwrap();
    let last_modified = dirty.last_modified.unwrap();
    assert_eq!(last_modified.seconds, newest);
    assert!(last_modified > commit_time);
}

#[test]
fn computes_summaries_of_several_worktrees_in_parallel() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let worktrees: Vec<_> = (0..4)
        .map(|index| {
            let path = repo.add_worktree(&format!("agent-{index}"), &["--detach"]);
            for file in 0..index {
                write(&path, &format!("new-{file}.txt"), "new\n");
            }
            path
        })
        .collect();
    let opened = repo.open();
    std::thread::scope(|scope| {
        let handles: Vec<_> = worktrees
            .iter()
            .map(|path| scope.spawn(|| opened.worktree_summary(path, Some("main")).unwrap()))
            .collect();
        for (index, handle) in handles.into_iter().enumerate() {
            assert_eq!(handle.join().unwrap().untracked, index);
        }
    });
}

#[test]
fn rejects_unknown_paths_and_base_branches() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let other = TestRepo::new();
    other.commit_file("a.txt", "a\n", "first");
    let opened = repo.open();
    assert!(matches!(
        opened.worktree_summary(&other.path, None),
        Err(Error::NotAWorktree { .. })
    ));
    assert!(matches!(
        opened.worktree_summary(&repo.path, Some("no-such-branch")),
        Err(Error::InvalidRevision { .. })
    ));
}
