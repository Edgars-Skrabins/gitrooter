use gitrooter_git::Error;

use crate::fixtures::write;
use crate::support::TestRepo;

fn subjects(repo: &TestRepo, path: &std::path::Path, base: &str, limit: usize) -> Vec<String> {
    repo.open()
        .worktree_commits(path, base, limit)
        .unwrap()
        .into_iter()
        .map(|commit| commit.subject)
        .collect()
}

#[test]
fn lists_commits_since_the_merge_base() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "one\n", "first");
    let agent = repo.add_worktree("agent", &["-b", "agent"]);
    repo.commit_file("main-only.txt", "main\n", "main moves on");
    for (name, subject) in [("b.txt", "agent one"), ("c.txt", "agent two")] {
        write(&agent, name, "x\n");
        repo.git_in(&agent, &["add", name]);
        repo.git_in(&agent, &["commit", "-q", "-m", subject]);
    }

    assert_eq!(
        subjects(&repo, &agent, "main", 10),
        ["agent two", "agent one"]
    );
    assert_eq!(subjects(&repo, &agent, "main", 1), ["agent two"]);
    assert!(subjects(&repo, &agent, "agent", 10).is_empty());
    assert_eq!(subjects(&repo, &repo.path, "agent", 10), ["main moves on"]);
    let git = repo.git_in(&agent, &["rev-list", "--count", "main..HEAD"]);
    assert_eq!(git.trim(), "2");
}

#[test]
fn rejects_unknown_base_branches() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    assert!(matches!(
        repo.open()
            .worktree_commits(&repo.path, "no-such-branch", 10),
        Err(Error::InvalidRevision { .. })
    ));
}
