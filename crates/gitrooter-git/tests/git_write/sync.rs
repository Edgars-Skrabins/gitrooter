use gitrooter_git::{Error, HttpsCredential, Operation, Progress, PushOptions};

use crate::support::{TestRepo, no_progress, with_origin};

fn push_from_peer(origin: &TestRepo, path: &str, contents: &str) -> String {
    let peer = TestRepo::cloned_from(origin);
    let id = peer.commit_file(path, contents, "peer change");
    peer.git(&["push", "-q", "origin", "main"]);
    id
}

#[test]
fn pushes_a_new_branch_with_upstream_and_progress() {
    let (repo, origin) = with_origin();
    repo.git(&["checkout", "-q", "-b", "feature"]);
    let feature = repo.commit_file("f.txt", "f\n", "feature");
    let mut updates = Vec::new();
    repo.open()
        .push("origin", "feature", true, false, None, |progress| {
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
fn pulls_with_merge() {
    let (repo, origin) = with_origin();
    let peer_commit = push_from_peer(&origin, "b.txt", "b\n");
    let local = repo.commit_file("c.txt", "c\n", "local change");
    repo.open().pull(false, None, no_progress).unwrap();
    assert_eq!(repo.parents("HEAD"), [local, peer_commit]);
    assert_eq!(repo.read("b.txt"), "b\n");
}

#[test]
fn pulls_with_rebase() {
    let (repo, origin) = with_origin();
    let peer_commit = push_from_peer(&origin, "b.txt", "b\n");
    repo.commit_file("c.txt", "c\n", "local change");
    repo.open().pull(true, None, no_progress).unwrap();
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
    let error = open.pull(false, None, no_progress).unwrap_err();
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
        .push("origin", "main", false, false, None, no_progress)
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
    let error = open
        .push("origin", "main", false, true, None, no_progress)
        .unwrap_err();
    assert!(
        matches!(&error, Error::Rejected { reason } if reason == "stale info"),
        "{error:?}"
    );
    open.fetch(Some("origin"), false, None, no_progress)
        .unwrap();
    open.push("origin", "main", false, true, None, no_progress)
        .unwrap();
    assert_eq!(origin.git(&["rev-parse", "main"]), local);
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
    open.pull_branch("origin", "feature", false, None, no_progress)
        .unwrap();
    assert_eq!(repo.head(), feature);
    assert_eq!(repo.read("f.txt"), "f\n");
    assert!(
        open.pull_branch("origin", "bad..name", false, None, no_progress)
            .is_err()
    );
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
