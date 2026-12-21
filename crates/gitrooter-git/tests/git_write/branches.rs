use gitrooter_git::{Error, Head, LocalChanges, Switched, branch_name_problem};

use crate::support::{TestRepo, with_origin};

fn current_head(repo: &TestRepo) -> Head {
    repo.open().info().unwrap().head
}

#[test]
fn creates_branches_with_and_without_checkout() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    let second = repo.commit_file("a.txt", "b\n", "second");
    let open = repo.open();
    open.create_branch("feature", None, false).unwrap();
    assert_eq!(repo.git(&["rev-parse", "feature"]), second);
    assert_eq!(current_head(&repo), Head::Branch("main".to_owned()));
    open.create_branch("old", Some(&first), true).unwrap();
    assert_eq!(current_head(&repo), Head::Branch("old".to_owned()));
    assert_eq!(repo.head(), first);
    assert_eq!(repo.read("a.txt"), "a\n");
}

#[test]
fn checks_out_branches_and_commits() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["branch", "feature"]);
    repo.commit_file("a.txt", "b\n", "second");
    let open = repo.open();
    open.switch_branch("feature", LocalChanges::Keep).unwrap();
    assert_eq!(current_head(&repo), Head::Branch("feature".to_owned()));
    assert_eq!(repo.read("a.txt"), "a\n");
    open.switch_branch("main", LocalChanges::Keep).unwrap();
    let id = repo.id(&first);
    open.switch_detached(&id, LocalChanges::Keep).unwrap();
    assert_eq!(current_head(&repo), Head::Detached(id));
}

#[test]
fn refuses_to_overwrite_local_changes_on_checkout() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["branch", "feature"]);
    repo.commit_file("a.txt", "b\n", "second");
    repo.write("a.txt", "local\n");
    let error = repo
        .open()
        .switch_branch("feature", LocalChanges::Keep)
        .unwrap_err();
    assert!(matches!(error, Error::UncommittedChanges), "{error:?}");
    assert_eq!(current_head(&repo), Head::Branch("main".to_owned()));
    assert_eq!(repo.read("a.txt"), "local\n");
}

#[test]
fn renames_and_deletes_branches() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["branch", "merged"]);
    repo.git(&["checkout", "-q", "-b", "unmerged"]);
    repo.commit_file("a.txt", "b\n", "second");
    repo.git(&["checkout", "-q", "main"]);
    let open = repo.open();
    open.rename_branch("merged", "renamed").unwrap();
    assert_eq!(
        repo.refs("refs/heads"),
        [
            "refs/heads/main",
            "refs/heads/renamed",
            "refs/heads/unmerged"
        ]
    );
    open.delete_branch("renamed", &repo.id("renamed")).unwrap();
    open.delete_branch("unmerged", &repo.id("unmerged"))
        .unwrap();
    assert_eq!(repo.refs("refs/heads"), ["refs/heads/main"]);
}

#[test]
fn deletes_a_branch_only_at_the_commit_that_was_checked() {
    let (repo, _origin) = with_origin();
    repo.git(&["branch", "agent", "--track", "origin/main"]);
    repo.git(&["branch", "plain"]);
    let checked = repo.id("agent");
    let open = repo.open();
    repo.git(&["checkout", "-q", "agent"]);
    let newer = repo.commit_file("b.txt", "b\n", "agent change");
    repo.git(&["checkout", "-q", "main"]);
    let error = open.delete_branch("agent", &checked).unwrap_err();
    match &error {
        Error::RefMoved { name, actual, .. } => {
            assert_eq!(name, "agent");
            assert_eq!(actual.as_ref().unwrap().as_str(), newer);
        }
        other => panic!("unexpected error {other:?}"),
    }
    open.delete_branch("agent", &repo.id("agent")).unwrap();
    assert!(!repo.git_succeeds(&["config", "--get-regexp", "^branch\\.agent\\."]));
    open.delete_branch("plain", &checked).unwrap();
    assert_eq!(repo.refs("refs/heads"), ["refs/heads/main"]);
}

#[test]
fn keeps_branches_that_a_worktree_is_using() {
    let repo = TestRepo::new();
    let base = repo.commit_file("a.txt", "a\n", "first");
    let linked = repo.sibling("linked");
    let linked = linked.to_string_lossy();
    repo.git(&["worktree", "add", "-q", "-b", "agent", &linked]);
    let open = repo.open();
    for branch in ["main", "agent"] {
        let error = open.delete_branch(branch, &repo.id(&base)).unwrap_err();
        assert!(
            matches!(&error, Error::BranchInUse { branch: used, .. } if used == branch),
            "{error:?}"
        );
    }
    let linked_repo = |args: &[&str]| {
        let mut full = vec!["-C", &*linked];
        full.extend(args);
        repo.git_succeeds(&full)
    };
    repo.commit_file("a.txt", "main\n", "second");
    std::fs::write(repo.sibling("linked").join("a.txt"), "agent\n").unwrap();
    assert!(linked_repo(&[
        "-c",
        "user.name=T",
        "-c",
        "user.email=t@example.com",
        "commit",
        "-q",
        "-a",
        "-m",
        "agent change",
    ]));
    assert!(!linked_repo(&["rebase", "-q", "main"]));
    let error = open.delete_branch("agent", &repo.id("agent")).unwrap_err();
    assert!(matches!(error, Error::BranchInUse { .. }), "{error:?}");
}

#[test]
fn keeps_remote_branches_with_newer_commits() {
    let (repo, origin) = with_origin();
    repo.git(&["push", "-q", "origin", "main:feature"]);
    let seen = repo.id("origin/feature");
    let peer = TestRepo::cloned_from(&origin);
    peer.git(&["checkout", "-q", "feature"]);
    let newer = peer.commit_file("f.txt", "f\n", "peer change");
    peer.git(&["push", "-q", "origin", "feature"]);
    let open = repo.open();
    let error = open
        .delete_remote_branch("origin", "feature", &seen, None)
        .unwrap_err();
    assert!(matches!(error, Error::RemoteChanged), "{error:?}");
    assert_eq!(origin.git(&["rev-parse", "feature"]), newer);
}

#[test]
fn sets_and_unsets_upstreams() {
    let (repo, _origin) = with_origin();
    repo.git(&["branch", "--unset-upstream", "main"]);
    let open = repo.open();
    open.set_upstream("main", Some("origin/main")).unwrap();
    assert_eq!(
        repo.git(&["rev-parse", "--abbrev-ref", "main@{upstream}"]),
        "origin/main"
    );
    open.set_upstream("main", None).unwrap();
    assert!(!repo.git_succeeds(&["rev-parse", "--abbrev-ref", "main@{upstream}"]));
}

#[test]
fn checks_out_a_remote_branch_as_a_tracking_branch() {
    let (repo, origin) = with_origin();
    let peer = TestRepo::cloned_from(&origin);
    peer.git(&["checkout", "-q", "-b", "feature"]);
    let feature = peer.commit_file("f.txt", "f\n", "feature");
    peer.git(&["push", "-q", "origin", "feature"]);
    repo.git(&["fetch", "-q", "origin"]);
    let open = repo.open();
    open.switch_new_branch("feature", Some("origin/feature"), true, LocalChanges::Keep)
        .unwrap();
    assert_eq!(current_head(&repo), Head::Branch("feature".to_owned()));
    assert_eq!(repo.head(), feature);
    assert_eq!(
        repo.git(&["rev-parse", "--abbrev-ref", "feature@{upstream}"]),
        "origin/feature"
    );
}

#[test]
fn deletes_remote_branches() {
    let (repo, origin) = with_origin();
    repo.git(&["push", "-q", "origin", "main:feature"]);
    assert_eq!(
        origin.refs("refs/heads"),
        ["refs/heads/feature", "refs/heads/main"]
    );
    repo.open()
        .delete_remote_branch("origin", "feature", &repo.id("origin/feature"), None)
        .unwrap();
    assert_eq!(origin.refs("refs/heads"), ["refs/heads/main"]);
    assert_eq!(
        repo.refs("refs/remotes/origin"),
        ["refs/remotes/origin/main"]
    );
}

#[test]
fn treats_option_like_branch_names_as_names() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["branch", "feature"]);
    let open = repo.open();
    let error = open
        .create_branch("-D", Some("feature"), false)
        .unwrap_err();
    assert!(
        matches!(&error, Error::InvalidRefName { name } if name == "-D"),
        "{error:?}"
    );
    assert!(open.create_branch("-D", Some("feature"), true).is_err());
    assert!(open.delete_branch("--all", &repo.id("feature")).is_err());
    assert!(open.switch_branch("--orphan", LocalChanges::Keep).is_err());
    assert!(open.rename_branch("feature", "-m").is_err());
    assert!(
        open.create_branch("feature", Some("--orphan"), false)
            .is_err()
    );
    assert_eq!(
        repo.refs("refs/heads"),
        ["refs/heads/feature", "refs/heads/main"]
    );
    assert_eq!(current_head(&repo), Head::Branch("main".to_owned()));
}

#[test]
fn rejects_malformed_branch_names() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let open = repo.open();
    for name in [
        "bad..name",
        "with space",
        "x:y",
        "ends.lock",
        "",
        "@",
        "HEAD",
        "ORIG_HEAD",
    ] {
        let error = open.create_branch(name, None, false).unwrap_err();
        assert!(
            matches!(error, Error::InvalidRefName { .. }),
            "{name}: {error:?}"
        );
    }
    open.create_branch("feature/ok-1", None, false).unwrap();
}

#[test]
fn live_branch_name_checks_agree_with_git() {
    let repo = TestRepo::new();
    let names = [
        "main",
        "feature/x",
        "a.b",
        "a@b",
        "@",
        "HEAD",
        "-x",
        "a b",
        "a~1",
        "a^",
        "a:b",
        "a?",
        "a*",
        "a[b",
        "a\\b",
        "a..b",
        "a@{1}",
        "/a",
        "a/",
        "a//b",
        ".a",
        "a/.b",
        "a.lock",
        "a.lock/b",
        "a.",
        "a/b.",
        "x\u{7f}",
        "ünïcode",
    ];
    for name in names {
        let full = format!("refs/heads/{name}");
        let accepted = repo.git_succeeds(&["check-ref-format", &full])
            && !["HEAD", "@"].contains(&name)
            && !name.starts_with('-');
        assert_eq!(branch_name_problem(name).is_none(), accepted, "{name}");
    }
}

#[test]
fn brings_local_changes_along_with_a_merge() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "one\ntwo\nthree\n", "first");
    repo.git(&["branch", "feature"]);
    repo.commit_file("a.txt", "one\ntwo\nthree\nfour\n", "second");
    repo.write("a.txt", "ONE\ntwo\nthree\nfour\n");
    let open = repo.open();
    let error = open
        .switch_branch("feature", LocalChanges::Keep)
        .unwrap_err();
    assert!(matches!(error, Error::UncommittedChanges), "{error:?}");
    let switched = open.switch_branch("feature", LocalChanges::Merge).unwrap();
    assert_eq!(switched, Switched::default());
    assert_eq!(current_head(&repo), Head::Branch("feature".to_owned()));
    assert_eq!(repo.read("a.txt"), "ONE\ntwo\nthree\n");
    assert!(open.stashes().unwrap().is_empty());
}

#[test]
fn reports_conflicts_when_bringing_changes_along() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "one\n", "first");
    repo.git(&["branch", "feature"]);
    repo.commit_file("a.txt", "two\n", "second");
    repo.write("a.txt", "local\n");
    let open = repo.open();
    let switched = open.switch_branch("feature", LocalChanges::Merge).unwrap();
    assert_eq!(current_head(&repo), Head::Branch("feature".to_owned()));
    assert_eq!(switched.conflicts, ["a.txt"]);
    let stashes = open.stashes().unwrap();
    assert_eq!(switched.autostash.as_ref(), stashes.first());
}

#[test]
fn discards_local_changes_when_switching() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["branch", "feature"]);
    repo.commit_file("a.txt", "b\n", "second");
    repo.write("a.txt", "local\n");
    let open = repo.open();
    open.switch_branch("feature", LocalChanges::Discard)
        .unwrap();
    assert_eq!(repo.read("a.txt"), "a\n");
    open.switch_branch("main", LocalChanges::Keep).unwrap();
    repo.write("a.txt", "local\n");
    open.switch_new_branch("fresh", Some(&first), false, LocalChanges::Discard)
        .unwrap();
    assert_eq!(current_head(&repo), Head::Branch("fresh".to_owned()));
    assert_eq!(repo.read("a.txt"), "a\n");
    open.switch_branch("main", LocalChanges::Keep).unwrap();
    repo.write("a.txt", "local\n");
    let id = repo.id(&first);
    open.switch_detached(&id, LocalChanges::Discard).unwrap();
    assert_eq!(current_head(&repo), Head::Detached(id));
    assert_eq!(repo.read("a.txt"), "a\n");
}

#[test]
fn tells_whether_a_branch_is_merged() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["branch", "merged"]);
    repo.git(&["checkout", "-q", "-b", "unmerged"]);
    repo.commit_file("a.txt", "b\n", "second");
    repo.git(&["checkout", "-q", "main"]);
    let open = repo.open();
    assert!(open.is_merged("merged", "HEAD").unwrap());
    assert!(!open.is_merged("unmerged", "HEAD").unwrap());
    assert!(open.is_merged("main", "unmerged").unwrap());
    assert!(open.is_merged("missing", "HEAD").is_err());
}

#[test]
fn upstream_and_remote_changes_show_up_without_reopening() {
    let (repo, _origin) = with_origin();
    repo.git(&["branch", "feature"]);
    let open = repo.open();
    let upstream = || {
        let branches = open.branches().unwrap();
        let feature = branches.iter().find(|branch| branch.name == "feature");
        feature.and_then(|branch| branch.upstream.clone())
    };
    assert_eq!(upstream(), None);
    open.set_upstream("feature", Some("origin/main")).unwrap();
    assert_eq!(upstream().as_deref(), Some("origin/main"));
    open.set_upstream("feature", None).unwrap();
    assert_eq!(upstream(), None);
    open.add_remote("backup", "https://example.com/r.git")
        .unwrap();
    assert_eq!(open.remotes().unwrap().len(), 2);
}

#[test]
fn full_refs_win_over_tags_with_the_same_name() {
    let (repo, _origin) = with_origin();
    let base = repo.head();
    repo.git(&["checkout", "-q", "-b", "feature"]);
    let feature = repo.commit_file("f.txt", "f\n", "feature");
    repo.git(&["push", "-q", "origin", "feature"]);
    repo.git(&["checkout", "-q", "main"]);
    repo.git(&["tag", "feature", &base]);
    repo.git(&["tag", "origin/feature", &base]);
    let open = repo.open();
    open.create_branch("copy", Some("refs/heads/feature"), false)
        .unwrap();
    assert_eq!(repo.git(&["rev-parse", "refs/heads/copy"]), feature);
    let remote = Some("refs/remotes/origin/feature");
    open.switch_new_branch("tracking", remote, true, LocalChanges::Keep)
        .unwrap();
    assert_eq!(repo.head(), feature);
    let upstream = |branch: &str| {
        repo.git(&[
            "for-each-ref",
            "--format=%(upstream)",
            &format!("refs/heads/{branch}"),
        ])
    };
    assert_eq!(upstream("tracking"), "refs/remotes/origin/feature");
    open.set_upstream("copy", remote).unwrap();
    assert_eq!(upstream("copy"), "refs/remotes/origin/feature");
    assert!(
        !open
            .is_merged("refs/heads/feature", "refs/heads/main")
            .unwrap()
    );
}
