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

#[test]
fn keeps_tag_message_lines_starting_with_a_hash() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    repo.open()
        .create_tag("v1", &repo.id(&first), Some("#42 release\n\n#43 notes\n"))
        .unwrap();
    assert_eq!(
        repo.git(&["tag", "-l", "--format=%(contents)", "v1"]),
        "#42 release\n\n#43 notes"
    );
}

#[test]
fn rejects_option_like_and_malformed_tag_names() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["tag", "v1"]);
    let open = repo.open();
    let id = repo.id(&first);
    for name in ["-d", "-l", "bad..tag", "x:y"] {
        let error = open.create_tag(name, &id, None).unwrap_err();
        assert!(
            matches!(error, gitrooter_git::Error::InvalidRefName { .. }),
            "{name}: {error:?}"
        );
    }
    assert!(open.delete_tag("-l").is_err());
    assert_eq!(repo.refs("refs/tags"), ["refs/tags/v1"]);
}

#[test]
fn resolves_revisions_to_commits() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    let second = repo.commit_file("a.txt", "b\n", "second");
    repo.git(&["tag", "-a", "v1", "-m", "one", &first]);
    let open = repo.open();
    assert_eq!(open.resolve_commit("HEAD").unwrap().as_str(), second);
    assert_eq!(open.resolve_commit("HEAD~1").unwrap().as_str(), first);
    assert_eq!(open.resolve_commit("v1").unwrap().as_str(), first);
    assert_eq!(open.resolve_commit(&first[..8]).unwrap().as_str(), first);
    for revision in ["", "-x", "missing", "HEAD~9"] {
        assert!(
            matches!(
                open.resolve_commit(revision),
                Err(gitrooter_git::Error::InvalidRevision { .. })
            ),
            "{revision}"
        );
    }
}
