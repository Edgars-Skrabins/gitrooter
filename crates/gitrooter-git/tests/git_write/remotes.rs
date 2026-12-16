use gitrooter_git::{Error, Remote};

use crate::support::TestRepo;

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
fn fails_for_unknown_remotes() {
    let repo = TestRepo::new();
    let error = repo.open().remove_remote("missing").unwrap_err();
    assert!(matches!(error, Error::GitFailed { .. }), "{error:?}");
}
