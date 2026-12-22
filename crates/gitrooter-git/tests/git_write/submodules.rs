use std::path::Path;
use std::time::Duration;

use gitrooter_git::{CancelFlag, Error, GitCli, HttpsCredential, Progress, Repository};

use crate::askpass::{EXPECTED_AUTHORIZATION, helper, serve_unauthorized};
use crate::clone::serve_silently;
use crate::support::{TestRepo, no_progress};

struct Project {
    top: TestRepo,
    _parts: Vec<TestRepo>,
}

fn allow_files(repo: &TestRepo) {
    repo.git(&["config", "--global", "protocol.file.allow", "always"]);
}

fn part(name: &str) -> TestRepo {
    let repo = TestRepo::new();
    allow_files(&repo);
    repo.commit_file(&format!("{name}.txt"), "part\n", name);
    repo
}

fn add_submodule(repo: &TestRepo, url: &str, path: &str, commit: &str) {
    let section = format!("submodule.{path}");
    repo.git(&[
        "config",
        "-f",
        ".gitmodules",
        &format!("{section}.path"),
        path,
    ]);
    repo.git(&[
        "config",
        "-f",
        ".gitmodules",
        &format!("{section}.url"),
        url,
    ]);
    repo.git(&["add", ".gitmodules"]);
    let entry = format!("160000,{commit},{path}");
    repo.git(&["update-index", "--add", "--cacheinfo", &entry]);
    repo.git(&["commit", "-q", "-m", "added a submodule"]);
}

fn project() -> Project {
    let (leaf, middle, top) = (part("leaf"), part("middle"), part("top"));
    add_submodule(&middle, &leaf.url(), "libs/leaf", &leaf.head());
    add_submodule(&top, &middle.url(), "libs/the middle", &middle.head());
    Project {
        top,
        _parts: vec![leaf, middle],
    }
}

fn clone(top: &TestRepo, cli: GitCli, dest: &Path) -> Repository {
    Repository::clone_with_cli(cli, &top.url(), dest, None, no_progress).unwrap()
}

#[test]
fn clones_nested_submodules_with_progress() {
    let Project { top, _parts } = project();
    let dest = top.sibling("copy");
    let mut updates = Vec::new();
    let failures = clone(&top, top.cli(), &dest)
        .clone_submodules(None, |progress: Progress| updates.push(progress))
        .unwrap();
    assert!(failures.is_empty(), "{failures:?}");
    let middle = dest.join("libs/the middle");
    assert!(middle.join("middle.txt").is_file());
    assert!(middle.join("libs/leaf/leaf.txt").is_file());
    assert!(
        updates.iter().any(
            |progress| progress.phase == "libs/the middle: Receiving objects"
                && progress.percent == 100
        ),
        "{updates:?}"
    );
}

#[test]
fn a_submodule_that_cannot_be_fetched_leaves_the_others() {
    let Project { top, _parts } = project();
    let missing = "../nowhere/missing.git";
    add_submodule(&top, missing, "broken", &top.head());
    let entry = format!("160000,{},unlisted", top.head());
    top.git(&["update-index", "--add", "--cacheinfo", &entry]);
    top.git(&["commit", "-q", "-m", "added a folder without an address"]);
    let dest = top.sibling("copy");
    let failures = clone(&top, top.cli(), &dest)
        .clone_submodules(None, no_progress)
        .unwrap();
    let paths: Vec<&str> = failures
        .iter()
        .map(|failure| failure.path.as_str())
        .collect();
    assert_eq!(paths, ["broken"]);
    assert!(dest.join("libs/the middle/middle.txt").is_file());
    assert!(dest.join("top.txt").is_file());
}

#[test]
fn repositories_without_submodules_have_nothing_to_clone() {
    let repo = part("plain");
    let failures = repo.open().clone_submodules(None, no_progress).unwrap();
    assert!(failures.is_empty());
}

#[test]
fn submodules_get_the_credential() {
    let server = serve_unauthorized();
    let top = part("top");
    add_submodule(&top, &server.url, "private", &top.head());
    let credential =
        HttpsCredential::for_plain_http_test_server("octocat", "secret-token", &server.host);
    let cli = top.cli().with_askpass(helper()).with_env("no_proxy", "*");
    let failures = clone(&top, cli, &top.sibling("copy"))
        .clone_submodules(Some(&credential), no_progress)
        .unwrap();
    assert!(
        matches!(failures[0].error, Error::AuthenticationFailed),
        "{failures:?}"
    );
    assert!(
        server
            .authorizations()
            .into_iter()
            .flatten()
            .any(|authorization| authorization == EXPECTED_AUTHORIZATION)
    );
}

#[test]
fn cancelling_stops_a_hanging_submodule() {
    let (url, connected, closed) = serve_silently();
    let top = part("top");
    add_submodule(&top, &url, "slow", &top.head());
    let cancel = CancelFlag::new();
    let trigger = cancel.clone();
    std::thread::spawn(move || {
        connected.recv_timeout(Duration::from_secs(30)).ok();
        trigger.cancel();
    });
    let error = clone(
        &top,
        top.cli().with_env("no_proxy", "*"),
        &top.sibling("copy"),
    )
    .cancelled_by(cancel.clone(), cancel)
    .clone_submodules(None, no_progress)
    .unwrap_err();
    assert!(matches!(error, Error::Cancelled), "{error:?}");
    assert!(closed.recv_timeout(Duration::from_secs(10)).is_ok());
}
