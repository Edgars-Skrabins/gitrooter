use gitrooter_git::{Branch, Repository};

use crate::support::{TestRepo, same_path};

fn find<'a>(branches: &'a [Branch], name: &str) -> &'a Branch {
    branches
        .iter()
        .find(|branch| branch.name == name)
        .unwrap_or_else(|| panic!("branch {name} missing"))
}

fn with_origin(repo: &TestRepo) -> TestRepo {
    let origin = TestRepo::bare();
    repo.git(&["remote", "add", "origin", &origin.path.to_string_lossy()]);
    origin
}

#[test]
fn lists_local_branches_with_head_and_targets() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["branch", "feature"]);
    let second = repo.commit_file("a.txt", "b\n", "second");
    let branches = repo.open().branches().unwrap();
    assert_eq!(branches.len(), 2);
    let main = find(&branches, "main");
    assert!(main.is_local);
    assert!(main.is_head);
    assert_eq!(main.full_ref, "refs/heads/main");
    assert_eq!(main.target.as_str(), second);
    assert_eq!(main.upstream, None);
    assert!(same_path(
        main.worktree_path.as_deref().unwrap(),
        &repo.path
    ));
    let feature = find(&branches, "feature");
    assert!(!feature.is_head);
    assert_eq!(feature.target.as_str(), first);
    assert_eq!(feature.worktree_path, None);
}

#[test]
fn reports_upstreams_with_ahead_and_behind_counts() {
    let repo = TestRepo::new();
    let _origin = with_origin(&repo);
    let base = repo.commit_file("a.txt", "a\n", "base");
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    repo.commit_file("a.txt", "b\n", "local");
    let tree = repo.git(&["rev-parse", &format!("{base}^{{tree}}")]);
    let remote_only = repo.git(&["commit-tree", &tree, "-p", &base, "-m", "remote"]);
    repo.git(&["update-ref", "refs/remotes/origin/main", &remote_only]);
    let branches = repo.open().branches().unwrap();
    let main = find(&branches, "main");
    assert_eq!(main.upstream.as_deref(), Some("origin/main"));
    assert_eq!((main.ahead, main.behind), (1, 1));
    let remote = find(&branches, "origin/main");
    assert!(!remote.is_local);
    assert!(!remote.is_head);
    assert_eq!(remote.full_ref, "refs/remotes/origin/main");
    assert_eq!(remote.target.as_str(), remote_only);
}

#[test]
fn skips_symbolic_remote_heads() {
    let repo = TestRepo::new();
    let _origin = with_origin(&repo);
    repo.commit_file("a.txt", "a\n", "base");
    repo.git(&["push", "-q", "origin", "main"]);
    repo.git(&["fetch", "-q", "origin"]);
    repo.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    let branches = repo.open().branches().unwrap();
    let names: Vec<&str> = branches.iter().map(|branch| branch.name.as_str()).collect();
    assert_eq!(names, vec!["main", "origin/main"]);
}

#[test]
fn reports_worktree_paths_and_heads_from_linked_worktrees() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let worktree = repo.add_worktree("linked", &["-b", "feature"]);
    let from_main = repo.open().branches().unwrap();
    let feature = find(&from_main, "feature");
    assert!(same_path(
        feature.worktree_path.as_deref().unwrap(),
        &worktree
    ));
    assert!(!feature.is_head);
    let from_linked = Repository::open(&worktree).unwrap().branches().unwrap();
    assert!(find(&from_linked, "feature").is_head);
    assert!(!find(&from_linked, "main").is_head);
    assert!(same_path(
        find(&from_linked, "main").worktree_path.as_deref().unwrap(),
        &repo.path
    ));
}

#[test]
fn lists_remotes_with_urls() {
    let repo = TestRepo::new();
    repo.git(&["remote", "add", "origin", "https://example.com/a.git"]);
    repo.git(&["remote", "add", "upstream", "https://example.com/b.git"]);
    repo.git(&[
        "remote",
        "set-url",
        "--push",
        "upstream",
        "https://example.com/push.git",
    ]);
    let remotes = repo.open().remotes().unwrap();
    assert_eq!(remotes.len(), 2);
    assert_eq!(remotes[0].name, "origin");
    assert_eq!(
        remotes[0].fetch_url.as_deref(),
        Some("https://example.com/a.git")
    );
    assert_eq!(
        remotes[0].push_url.as_deref(),
        Some("https://example.com/a.git")
    );
    assert_eq!(remotes[1].name, "upstream");
    assert_eq!(
        remotes[1].fetch_url.as_deref(),
        Some("https://example.com/b.git")
    );
    assert_eq!(
        remotes[1].push_url.as_deref(),
        Some("https://example.com/push.git")
    );
}

#[test]
fn lists_lightweight_and_annotated_tags() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["tag", "v1"]);
    let second = repo.commit_file("a.txt", "b\n", "second");
    repo.git(&["tag", "-a", "v2", "-m", "Release two\n\nDetails"]);
    let tags = repo.open().tags().unwrap();
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0].name, "v1");
    assert_eq!(tags[0].target.as_str(), first);
    assert!(!tags[0].is_annotated);
    assert_eq!(tags[0].message, None);
    assert_eq!(tags[1].name, "v2");
    assert_eq!(tags[1].target.as_str(), second);
    assert!(tags[1].is_annotated);
    assert_eq!(tags[1].message.as_deref(), Some("Release two\n\nDetails"));
}

#[test]
fn dates_tags_by_tagger_or_commit() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.git(&["add", "a.txt"]);
    repo.set_clock(1_800_000_000);
    repo.git(&["commit", "-q", "-m", "first"]);
    repo.git(&["tag", "light"]);
    repo.set_clock(1_900_000_000);
    repo.git(&["tag", "-a", "annotated", "-m", "later"]);
    let tags = repo.open().tags().unwrap();
    let seconds = |name: &str| {
        tags.iter()
            .find(|tag| tag.name == name)
            .and_then(|tag| tag.time)
            .map(|time| time.seconds)
    };
    assert_eq!(seconds("light"), Some(1_800_000_000));
    assert_eq!(seconds("annotated"), Some(1_900_000_000));
}

#[test]
fn lists_stashes_newest_first() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.write("a.txt", "b\n");
    repo.git(&["stash", "push", "-q", "-m", "older change"]);
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.write("a.txt", "c\n");
    repo.git(&["stash", "push", "-q"]);
    let stashes = repo.open().stashes().unwrap();
    assert_eq!(stashes.len(), 2);
    assert_eq!(stashes[0].index, 0);
    assert_eq!(stashes[0].branch.as_deref(), Some("feature"));
    assert!(stashes[0].message.ends_with("first"));
    assert_eq!(
        stashes[0].id.as_str(),
        repo.git(&["rev-parse", "stash@{0}"])
    );
    assert_eq!(stashes[1].index, 1);
    assert_eq!(stashes[1].branch.as_deref(), Some("main"));
    assert_eq!(stashes[1].message, "older change");
    assert_eq!(
        stashes[1].id.as_str(),
        repo.git(&["rev-parse", "stash@{1}"])
    );
    assert!(stashes[0].time.seconds > stashes[1].time.seconds);
}

#[test]
fn lists_nothing_without_stashes() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    assert!(repo.open().stashes().unwrap().is_empty());
}

#[test]
fn resolves_the_default_branch() {
    let repo = TestRepo::new();
    repo.git(&["checkout", "-q", "-b", "trunk"]);
    repo.commit_file("a.txt", "a\n", "first");
    assert_eq!(
        repo.open().default_branch().unwrap().as_deref(),
        Some("trunk")
    );
    repo.git(&["branch", "master"]);
    assert_eq!(
        repo.open().default_branch().unwrap().as_deref(),
        Some("master")
    );
    repo.git(&["branch", "main"]);
    assert_eq!(
        repo.open().default_branch().unwrap().as_deref(),
        Some("main")
    );
    let head = repo.head();
    repo.git(&["update-ref", "refs/remotes/origin/develop", &head]);
    repo.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/develop",
    ]);
    assert_eq!(
        repo.open().default_branch().unwrap().as_deref(),
        Some("origin/develop")
    );
    repo.git(&["branch", "develop"]);
    assert_eq!(
        repo.open().default_branch().unwrap().as_deref(),
        Some("develop")
    );
}

#[test]
fn lists_nothing_in_an_unborn_repository() {
    let repo = TestRepo::new();
    let opened = repo.open();
    assert!(opened.branches().unwrap().is_empty());
    assert!(opened.tags().unwrap().is_empty());
    assert!(opened.remotes().unwrap().is_empty());
    assert_eq!(opened.default_branch().unwrap().as_deref(), Some("main"));
}

#[test]
fn damaged_references_do_not_hide_the_others() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["tag", "good"]);
    let missing = format!("{}\n", "12".repeat(20));
    for (name, contents) in [
        ("refs/heads/lost", missing.as_str()),
        ("refs/heads/empty", ""),
        ("refs/heads/garbled", "\0\0\0\0"),
        ("refs/remotes/origin/lost", missing.as_str()),
        ("refs/tags/lost", missing.as_str()),
        ("refs/tags/empty", ""),
    ] {
        let path = repo.path.join(".git").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }
    let open = repo.open();
    let branches = open.branches().unwrap();
    let names: Vec<&str> = branches.iter().map(|branch| branch.name.as_str()).collect();
    assert_eq!(names, ["main"]);
    let tags = open.tags().unwrap();
    let names: Vec<&str> = tags.iter().map(|tag| tag.name.as_str()).collect();
    assert_eq!(names, ["good"]);
    let page = open.log(&gitrooter_git::LogQuery::default()).unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].refs.len(), 2);
}

#[test]
fn counts_follow_moving_branches() {
    let repo = TestRepo::new();
    let _origin = with_origin(&repo);
    repo.commit_file("a.txt", "a\n", "base");
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    let open = repo.open();
    let counts = || {
        let branches = open.branches().unwrap();
        let main = find(&branches, "main");
        (main.ahead, main.behind)
    };
    assert_eq!(counts(), (0, 0));
    repo.commit_file("a.txt", "b\n", "one");
    assert_eq!(counts(), (1, 0));
    assert_eq!(counts(), (1, 0));
    repo.commit_file("a.txt", "c\n", "two");
    assert_eq!(counts(), (2, 0));
    repo.git(&["push", "-q"]);
    repo.git(&["reset", "-q", "--hard", "HEAD~1"]);
    assert_eq!(counts(), (0, 1));
}

#[test]
fn counts_change_when_a_shallow_clone_gets_more_history() {
    let source = TestRepo::new();
    source.commit_file("a.txt", "0\n", "base");
    source.git(&["branch", "old"]);
    for number in 1..=5 {
        source.commit_file("a.txt", &format!("{number}\n"), "more");
    }
    let clone = source.sibling("clone");
    let url = format!("file://{}", source.path.display()).replace('\\', "/");
    let path = clone.display().to_string();
    source.git(&[
        "clone",
        "-q",
        "--no-single-branch",
        "--depth=1",
        &url,
        &path,
    ]);
    source.git_in(
        &clone,
        &["branch", "-q", "--set-upstream-to=origin/old", "main"],
    );
    let open = Repository::open(&clone).unwrap();
    let counts = || {
        let branches = open.branches().unwrap();
        let main = find(&branches, "main");
        (main.ahead, main.behind)
    };
    assert_eq!(counts(), (1, 1));
    source.git_in(&clone, &["fetch", "-q", "--unshallow"]);
    assert_eq!(counts(), (5, 0));
}

#[test]
fn compares_a_branch_with_its_base() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit_file("b.txt", "b\n", "agent one");
    repo.commit_file("c.txt", "c\n", "agent two");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_file("a.txt", "b\n", "main work");
    let open = repo.open();
    let subjects = |base: Option<&str>, limit: usize| {
        let compared = open.compare_refs("feature", base, limit).unwrap();
        let commits: Vec<String> = compared
            .commits
            .into_iter()
            .map(|commit| commit.subject)
            .collect();
        (compared.ahead, compared.behind, commits)
    };
    let (ahead, behind, mut commits) = subjects(Some("main"), 10);
    commits.sort();
    assert_eq!((ahead, behind), (2, 1));
    assert_eq!(commits, ["agent one", "agent two"]);
    assert_eq!(subjects(Some("main"), 1).2.len(), 1);
    assert_eq!(subjects(None, 10).2.len(), 3);
    assert!(open.compare_refs("gone", None, 1).is_err());
    assert!(open.compare_refs("--all", None, 1).is_err());
}

#[test]
fn branches_know_when_they_were_last_committed_to() {
    let repo = TestRepo::new();
    repo.set_clock(1_700_000_000);
    repo.commit_file("a.txt", "a\n", "first");
    let branches = repo.open().branches().unwrap();
    assert_eq!(find(&branches, "main").committed_at, 1_700_000_060);
}
