use gitrooter_git::{Error, Remote};

use crate::support::{TestRepo, with_origin};

fn remotes(repo: &TestRepo) -> Vec<Remote> {
    repo.open().remotes().unwrap()
}

#[test]
fn adds_renames_updates_and_removes_remotes() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let open = repo.open();
    open.add_remote("origin", "https://example.com/one.git")
        .unwrap();
    assert_eq!(
        remotes(&repo),
        [Remote {
            name: "origin".to_owned(),
            fetch_url: Some("https://example.com/one.git".to_owned()),
            push_url: Some("https://example.com/one.git".to_owned()),
            has_own_push_url: false,
        }]
    );
    open.rename_remote("origin", "upstream").unwrap();
    open.set_remote_url("upstream", "https://example.com/two.git")
        .unwrap();
    let renamed = remotes(&repo);
    assert_eq!(renamed.len(), 1);
    assert_eq!(renamed[0].name, "upstream");
    assert_eq!(
        renamed[0].fetch_url.as_deref(),
        Some("https://example.com/two.git")
    );
    open.remove_remote("upstream").unwrap();
    assert!(remotes(&repo).is_empty());
}

#[test]
fn sets_and_clears_separate_push_urls() {
    let repo = TestRepo::new();
    let open = repo.open();
    open.add_remote("origin", "https://example.com/fetch.git")
        .unwrap();
    open.set_remote_push_url("origin", None).unwrap();
    open.set_remote_push_url("origin", Some("https://example.com/push.git"))
        .unwrap();
    open.set_remote_push_url("origin", Some("https://example.com/push2.git"))
        .unwrap();
    let remote = remotes(&repo).remove(0);
    assert_eq!(
        remote.fetch_url.as_deref(),
        Some("https://example.com/fetch.git")
    );
    assert_eq!(
        remote.push_url.as_deref(),
        Some("https://example.com/push2.git")
    );
    open.set_remote_push_url("origin", None).unwrap();
    let remote = remotes(&repo).remove(0);
    assert_eq!(
        remote.push_url.as_deref(),
        Some("https://example.com/fetch.git")
    );
}

#[test]
fn tells_whether_a_push_url_is_configured() {
    let repo = TestRepo::new();
    let open = repo.open();
    let url = "https://example.com/old.git";
    open.add_remote("team.fork", url).unwrap();
    assert!(!remotes(&repo)[0].has_own_push_url);
    open.set_remote_push_url("team.fork", Some(url)).unwrap();
    let remote = remotes(&repo).remove(0);
    assert_eq!(remote.push_url, remote.fetch_url);
    assert!(remote.has_own_push_url);
    open.set_remote_url("team.fork", "https://example.com/new.git")
        .unwrap();
    open.set_remote_push_url("team.fork", None).unwrap();
    let remote = remotes(&repo).remove(0);
    assert_eq!(
        remote.push_url.as_deref(),
        Some("https://example.com/new.git")
    );
    assert!(!remote.has_own_push_url);
}

#[test]
fn rejects_invalid_remote_names() {
    let repo = TestRepo::new();
    let open = repo.open();
    for name in ["", "-x", "bad..name", "a b", "x:y", "trailing/"] {
        let error = open
            .add_remote(name, "https://example.com/r.git")
            .unwrap_err();
        assert!(
            matches!(error, Error::InvalidRefName { .. }),
            "{name}: {error:?}"
        );
    }
    open.add_remote("team/origin", "https://example.com/r.git")
        .unwrap();
    assert!(matches!(
        open.rename_remote("team/origin", "bad..name"),
        Err(Error::InvalidRefName { .. })
    ));
    assert_eq!(open.check_remote_name("fork").unwrap(), "fork");
    assert_eq!(remotes(&repo)[0].name, "team/origin");
}

#[test]
fn fails_for_unknown_remotes() {
    let repo = TestRepo::new();
    let error = repo.open().remove_remote("missing").unwrap_err();
    assert!(matches!(error, Error::GitFailed { .. }), "{error:?}");
}

#[test]
fn open_repositories_see_config_changes() {
    let (repo, origin) = with_origin();
    let open = repo.open();
    assert_eq!(open.remotes().unwrap().len(), 1);
    open.add_remote("mirror", &origin.url()).unwrap();
    assert_eq!(open.remotes().unwrap().len(), 2);
    open.rename_remote("origin", "upstream").unwrap();
    let names: Vec<String> = open
        .remotes()
        .unwrap()
        .into_iter()
        .map(|remote| remote.name)
        .collect();
    assert_eq!(names, ["mirror", "upstream"]);
    let branches = open.branches().unwrap();
    let main = branches
        .iter()
        .find(|branch| branch.name == "main")
        .unwrap();
    assert_eq!(main.upstream.as_deref(), Some("upstream/main"));
    assert!(main.is_head);
}
