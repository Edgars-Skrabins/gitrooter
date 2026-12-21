use gitrooter_git::{
    CommitId, Error, ForcePush, HeadState, HttpsCredential, Operation, Progress, PushOptions,
    Repository, Result,
};

use crate::support::{TestRepo, no_progress, with_origin};

fn push_from_peer(origin: &TestRepo, path: &str, contents: &str) -> String {
    let peer = TestRepo::cloned_from(origin);
    let id = peer.commit_file(path, contents, "peer change");
    peer.git(&["push", "-q", "origin", "main"]);
    id
}

fn pull(repo: &Repository, branch: &str, rebase: bool) -> Result<()> {
    let commit = repo.fetch_branch("origin", branch, None, no_progress)?;
    repo.integrate_fetched("origin", branch, &commit, rebase)
}

fn force(repo: &Repository, branch: &str, shown: &ForcePush) -> Result<()> {
    let options = PushOptions {
        force: Some(shown.lease.clone()),
        ..PushOptions::default()
    };
    repo.push_with("origin", branch, options, None, no_progress)
}

#[test]
fn pushes_a_new_branch_with_upstream_and_progress() {
    let (repo, origin) = with_origin();
    repo.git(&["checkout", "-q", "-b", "feature"]);
    let feature = repo.commit_file("f.txt", "f\n", "feature");
    let mut updates = Vec::new();
    repo.open()
        .push("origin", "feature", true, None, |progress| {
            updates.push(progress)
        })
        .unwrap();
    assert_eq!(origin.git(&["rev-parse", "refs/heads/feature"]), feature);
    assert_eq!(
        repo.git(&["rev-parse", "--abbrev-ref", "feature@{upstream}"]),
        "origin/feature"
    );
    assert!(
        updates
            .iter()
            .any(|progress: &Progress| progress.phase == "Writing objects"
                && progress.percent == 100),
        "{updates:?}"
    );
}

#[test]
fn fetches_one_remote_or_all_with_pruning() {
    let (repo, origin) = with_origin();
    let peer_commit = push_from_peer(&origin, "b.txt", "b\n");
    repo.git(&["push", "-q", "origin", "main:stale"]);
    let open = repo.open();
    open.fetch(Some("origin"), false, None, no_progress)
        .unwrap();
    assert_eq!(repo.git(&["rev-parse", "origin/main"]), peer_commit);
    origin.git(&["branch", "-D", "stale"]);
    let stale = "refs/remotes/origin/stale".to_owned();
    open.fetch(None, false, None, no_progress).unwrap();
    assert!(repo.refs("refs/remotes/origin").contains(&stale));
    open.fetch(None, true, None, no_progress).unwrap();
    let remaining = repo.refs("refs/remotes/origin");
    assert!(!remaining.contains(&stale));
    assert!(remaining.contains(&"refs/remotes/origin/main".to_owned()));
}

#[test]
fn fetches_commits_by_id_without_leaving_refs() {
    let (repo, origin) = with_origin();
    let commit: CommitId = push_from_peer(&origin, "b.txt", "b\n").parse().unwrap();
    let commits = [commit.clone(), repo.id("HEAD")];
    let before = repo.refs("refs");
    let open = repo.open();
    for _ in 0..2 {
        open.fetch_commits("origin", &commits, None, no_progress)
            .unwrap();
    }
    assert_eq!(repo.subject(commit.as_str()), "peer change");
    assert_eq!(repo.refs("refs"), before);
    assert!(!repo.exists(".git/FETCH_HEAD"));
}

#[test]
fn pulls_with_merge() {
    let (repo, origin) = with_origin();
    let peer_commit = push_from_peer(&origin, "b.txt", "b\n");
    let local = repo.commit_file("c.txt", "c\n", "local change");
    pull(&repo.open(), "main", false).unwrap();
    assert_eq!(repo.parents("HEAD"), [local, peer_commit]);
    assert_eq!(repo.read("b.txt"), "b\n");
    assert_eq!(
        repo.subject("HEAD"),
        "Merge remote-tracking branch 'origin/main'"
    );
    assert!(repo.refs("refs/gitrooter").is_empty());
}

#[test]
fn a_branch_switched_during_the_fetch_stops_the_pull() {
    let (repo, origin) = with_origin();
    repo.git(&["branch", "feat"]);
    let peer_commit = push_from_peer(&origin, "b.txt", "b\n");
    let open = repo.open();
    let started = open.head_state().unwrap();
    let base = repo.head();
    let commit = open
        .fetch_branch("origin", "main", None, no_progress)
        .unwrap();
    assert_eq!(commit.as_str(), peer_commit);
    repo.git(&["checkout", "-q", "feat"]);
    let error = open.expect_head(&started).unwrap_err();
    match &error {
        Error::HeadChanged { expected, actual } => {
            assert_eq!(expected.branch.as_deref(), Some("main"));
            assert_eq!(actual.branch.as_deref(), Some("feat"));
        }
        other => panic!("unexpected error {other:?}"),
    }
    assert_eq!(
        repo.git(&["rev-parse", "feat", "main"]),
        format!("{base}\n{base}")
    );
}

#[test]
fn a_commit_made_during_the_fetch_stops_the_pull() {
    let (repo, origin) = with_origin();
    push_from_peer(&origin, "b.txt", "b\n");
    let open = repo.open();
    let started = open.head_state().unwrap();
    open.fetch_branch("origin", "main", None, no_progress)
        .unwrap();
    let agent = repo.commit_file("c.txt", "c\n", "agent change");
    let error = open.expect_head(&started).unwrap_err();
    assert!(
        matches!(&error, Error::HeadChanged { actual, .. }
            if actual.commit.as_ref().is_some_and(|commit| commit.as_str() == agent)),
        "{error:?}"
    );
    open.expect_head(&open.head_state().unwrap()).unwrap();
}

#[test]
fn pulls_over_local_changes_report_uncommitted_changes() {
    let (repo, origin) = with_origin();
    push_from_peer(&origin, "a.txt", "peer\n");
    let open = repo.open();
    repo.write("a.txt", "local\n");
    for rebase in [false, true] {
        let error = pull(&open, "main", rebase).unwrap_err();
        assert!(matches!(error, Error::UncommittedChanges), "{error:?}");
        assert_eq!(repo.read("a.txt"), "local\n");
    }
    repo.git(&["checkout", "-q", "--", "a.txt"]);
    push_from_peer(&origin, "new.txt", "peer\n");
    repo.write("new.txt", "local\n");
    let error = pull(&open, "main", false).unwrap_err();
    assert!(matches!(error, Error::UncommittedChanges), "{error:?}");
    assert_eq!(repo.read("new.txt"), "local\n");
}

#[test]
fn pulls_with_rebase_drop_commits_the_remote_rewrote() {
    let (repo, origin) = with_origin();
    let peer = TestRepo::cloned_from(&origin);
    peer.commit_file("b.txt", "old\n", "old version");
    peer.git(&["push", "-q", "origin", "main"]);
    repo.git(&["pull", "-q", "--ff-only"]);
    repo.commit_file("c.txt", "c\n", "local change");
    peer.write("b.txt", "new\n");
    peer.git(&["commit", "-q", "-a", "--amend", "-m", "new version"]);
    peer.git(&["push", "-q", "--force", "origin", "main"]);
    pull(&repo.open(), "main", true).unwrap();
    assert_eq!(repo.parents("HEAD"), [peer.head()]);
    assert_eq!(repo.read("b.txt"), "new\n");
}

#[test]
fn pulls_follow_the_configured_fast_forward_mode() {
    let (repo, origin) = with_origin();
    push_from_peer(&origin, "b.txt", "b\n");
    repo.git(&["config", "pull.ff", "false"]);
    pull(&repo.open(), "main", false).unwrap();
    assert_eq!(repo.parents("HEAD").len(), 2);
    repo.commit_file("c.txt", "c\n", "local change");
    push_from_peer(&origin, "d.txt", "d\n");
    repo.git(&["config", "pull.ff", "only"]);
    let error = pull(&repo.open(), "main", false).unwrap_err();
    assert!(
        matches!(&error, Error::GitFailed { stderr, .. } if stderr.contains("fast-forward")),
        "{error:?}"
    );
}

#[test]
fn pulls_into_a_branch_without_commits() {
    let (_repo, origin) = with_origin();
    let empty = TestRepo::new();
    empty.git(&["remote", "add", "origin", &origin.url()]);
    let open = empty.open();
    let unborn = HeadState {
        branch: Some("main".to_owned()),
        commit: None,
    };
    assert_eq!(open.head_state().unwrap(), unborn);
    pull(&open, "main", true).unwrap();
    assert_eq!(empty.read("a.txt"), "base\n");
}

#[test]
fn pulls_with_rebase() {
    let (repo, origin) = with_origin();
    let peer_commit = push_from_peer(&origin, "b.txt", "b\n");
    repo.commit_file("c.txt", "c\n", "local change");
    pull(&repo.open(), "main", true).unwrap();
    assert_eq!(repo.parents("HEAD"), [peer_commit]);
    assert_eq!(repo.subject("HEAD"), "local change");
    assert_eq!(repo.read("b.txt"), "b\n");
}

#[test]
fn reports_pull_conflicts_and_aborts() {
    let (repo, origin) = with_origin();
    push_from_peer(&origin, "a.txt", "peer\n");
    let local = repo.commit_file("a.txt", "local\n", "local change");
    let open = repo.open();
    let error = pull(&open, "main", false).unwrap_err();
    assert!(
        matches!(&error, Error::Conflict { paths } if paths == &["a.txt"]),
        "{error:?}"
    );
    assert_eq!(open.info().unwrap().operation, Operation::Merge);
    open.abort_operation().unwrap();
    assert_eq!(open.info().unwrap().operation, Operation::None);
    assert_eq!(repo.head(), local);
}

#[test]
fn rejects_non_fast_forward_pushes() {
    let (repo, origin) = with_origin();
    let peer_commit = push_from_peer(&origin, "b.txt", "b\n");
    repo.commit_file("c.txt", "c\n", "local change");
    let error = repo
        .open()
        .push("origin", "main", false, None, no_progress)
        .unwrap_err();
    assert!(
        matches!(&error, Error::Rejected { reason } if reason == "fetch first"),
        "{error:?}"
    );
    assert_eq!(origin.git(&["rev-parse", "main"]), peer_commit);
}

#[test]
fn force_pushes_with_lease() {
    let (repo, origin) = with_origin();
    push_from_peer(&origin, "b.txt", "b\n");
    let local = repo.commit_file("c.txt", "c\n", "local change");
    let open = repo.open();
    let shown = open.force_push("origin", "main").unwrap();
    assert_eq!(shown.dropped, 0);
    let error = force(&open, "main", &shown).unwrap_err();
    assert!(matches!(error, Error::RemoteChanged), "{error:?}");
    open.fetch(Some("origin"), false, None, no_progress)
        .unwrap();
    let shown = open.force_push("origin", "main").unwrap();
    assert_eq!(shown.dropped, 1);
    force(&open, "main", &shown).unwrap();
    assert_eq!(origin.git(&["rev-parse", "main"]), local);
}

#[test]
fn a_fetch_after_the_dialog_opened_does_not_renew_the_lease() {
    let (repo, origin) = with_origin();
    repo.commit_file("c.txt", "c\n", "local change");
    let open = repo.open();
    let shown = open.force_push("origin", "main").unwrap();
    let peer_commit = push_from_peer(&origin, "b.txt", "b\n");
    open.fetch(None, false, None, no_progress).unwrap();
    let error = force(&open, "main", &shown).unwrap_err();
    assert!(
        matches!(&error, Error::RefMoved { name, .. } if name == "origin/main"),
        "{error:?}"
    );
    assert_eq!(origin.git(&["rev-parse", "main"]), peer_commit);
    let before = shown.lease.remote.unwrap();
    repo.git(&["update-ref", "refs/remotes/origin/main", before.as_str()]);
    let shown = open.force_push("origin", "main").unwrap();
    let error = force(&open, "main", &shown).unwrap_err();
    assert!(matches!(error, Error::RemoteChanged), "{error:?}");
    assert_eq!(origin.git(&["rev-parse", "main"]), peer_commit);
}

#[test]
fn a_local_commit_after_the_dialog_opened_stops_the_force_push() {
    let (repo, origin) = with_origin();
    let base = repo.head();
    let open = repo.open();
    let shown = open.force_push("origin", "main").unwrap();
    repo.commit_file("c.txt", "c\n", "agent change");
    let error = force(&open, "main", &shown).unwrap_err();
    assert!(
        matches!(&error, Error::RefMoved { name, .. } if name == "main"),
        "{error:?}"
    );
    assert_eq!(origin.git(&["rev-parse", "main"]), base);
}

#[test]
fn force_pushing_an_unknown_branch_expects_it_to_be_missing() {
    let (repo, origin) = with_origin();
    repo.git(&["checkout", "-q", "-b", "feature"]);
    let feature = repo.commit_file("f.txt", "f\n", "feature");
    let open = repo.open();
    let shown = open.force_push("origin", "feature").unwrap();
    assert_eq!((shown.lease.remote.as_ref(), shown.dropped), (None, 0));
    force(&open, "feature", &shown).unwrap();
    assert_eq!(origin.git(&["rev-parse", "feature"]), feature);
    repo.git(&["update-ref", "-d", "refs/remotes/origin/feature"]);
    repo.commit_file("f.txt", "g\n", "more");
    let shown = open.force_push("origin", "feature").unwrap();
    let error = force(&open, "feature", &shown).unwrap_err();
    assert!(matches!(error, Error::RemoteChanged), "{error:?}");
}

#[test]
fn requires_an_askpass_program_for_credentials() {
    let (repo, _origin) = with_origin();
    let credential = HttpsCredential::new("octocat", "secret", "github.com");
    let error = repo
        .open()
        .fetch(Some("origin"), false, Some(&credential), no_progress)
        .unwrap_err();
    assert!(matches!(error, Error::AskpassNotConfigured), "{error:?}");
}

#[test]
fn fetches_with_a_credential_over_a_file_url() {
    let (repo, origin) = with_origin();
    let peer_commit = push_from_peer(&origin, "b.txt", "b\n");
    let credential = HttpsCredential::new("octocat", "secret", "github.com");
    let cli = repo.cli().with_askpass(crate::askpass::helper());
    let open = gitrooter_git::Repository::open_with_cli(&repo.path, cli).unwrap();
    open.fetch(Some("origin"), false, Some(&credential), no_progress)
        .unwrap();
    assert_eq!(repo.git(&["rev-parse", "origin/main"]), peer_commit);
}

#[test]
fn pulls_a_chosen_remote_branch() {
    let (repo, origin) = with_origin();
    let peer = TestRepo::cloned_from(&origin);
    peer.git(&["checkout", "-q", "-b", "feature"]);
    let feature = peer.commit_file("f.txt", "f\n", "feature");
    peer.git(&["push", "-q", "origin", "feature"]);
    let open = repo.open();
    pull(&open, "feature", false).unwrap();
    assert_eq!(repo.head(), feature);
    assert_eq!(repo.read("f.txt"), "f\n");
    assert!(pull(&open, "bad..name", false).is_err());
    assert!(pull(&open, "gone", false).is_err());
}

#[test]
fn pushes_tags_with_the_branch_when_asked() {
    let (repo, origin) = with_origin();
    let tagged = repo.commit_file("c.txt", "c\n", "tagged");
    repo.git(&["tag", "v1"]);
    repo.git(&["tag", "-a", "-m", "release", "v2"]);
    let open = repo.open();
    open.push_with("origin", "main", PushOptions::default(), None, no_progress)
        .unwrap();
    assert!(origin.refs("refs/tags").is_empty());
    let options = PushOptions {
        tags: true,
        ..PushOptions::default()
    };
    open.push_with("origin", "main", options, None, no_progress)
        .unwrap();
    assert_eq!(origin.refs("refs/tags"), ["refs/tags/v1", "refs/tags/v2"]);
    assert_eq!(origin.git(&["rev-parse", "v1"]), tagged);
}
