use crate::support::{TestRepo, with_origin};

#[test]
fn creates_lightweight_and_annotated_tags() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    repo.commit_file("a.txt", "b\n", "second");
    let open = repo.open();
    let id = repo.id(&first);
    open.create_tag("v1", &id, None).unwrap();
    open.create_tag("v2", &id, Some("release two\n\nnotes"))
        .unwrap();
    assert_eq!(repo.git(&["cat-file", "-t", "refs/tags/v1"]), "commit");
    assert_eq!(repo.git(&["cat-file", "-t", "refs/tags/v2"]), "tag");
    assert_eq!(repo.git(&["rev-parse", "v1"]), first);
    assert_eq!(repo.git(&["rev-parse", "v2^{commit}"]), first);
    assert_eq!(
        repo.git(&["tag", "-l", "--format=%(contents)", "v2"]),
        "release two\n\nnotes"
    );
    open.delete_tag("v1").unwrap();
    assert_eq!(repo.refs("refs/tags"), ["refs/tags/v2"]);
}

#[test]
fn pushes_and_deletes_remote_tags() {
    let (repo, origin) = with_origin();
    let open = repo.open();
    open.create_tag("v1", &repo.id("HEAD"), Some("one"))
        .unwrap();
    open.push_tag("origin", "v1", None).unwrap();
    assert_eq!(origin.refs("refs/tags"), ["refs/tags/v1"]);
    open.delete_remote_tag("origin", "v1", None).unwrap();
    assert!(origin.refs("refs/tags").is_empty());
    assert_eq!(repo.refs("refs/tags"), ["refs/tags/v1"]);
}
