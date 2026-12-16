use gitrooter_git::{ChangeKind, CommitId, Error};

use crate::support::TestRepo;

fn id(text: &str) -> CommitId {
    text.parse().unwrap()
}

#[test]
fn describes_a_commit_with_changed_files() {
    let repo = TestRepo::new();
    repo.write("rename-me.txt", "one\ntwo\nthree\nfour\nfive\n");
    repo.write("keep.txt", "keep\n");
    repo.write("gone.txt", "gone\n");
    repo.write_bytes("image.bin", &[0, 1, 2, 3]);
    let first = repo.commit("first");
    repo.git(&["mv", "rename-me.txt", "renamed.txt"]);
    repo.write("renamed.txt", "one\ntwo\nthree\nfour\nfive\nsix\n");
    repo.write("keep.txt", "kept\nmore\n");
    std::fs::remove_file(repo.path.join("gone.txt")).unwrap();
    repo.write("added.txt", "new\n");
    repo.write_bytes("image.bin", &[0, 9, 9, 9]);
    let second = repo.commit("Second subject\n\nBody line");
    let details = repo.open().commit_details(&id(&second)).unwrap();
    assert_eq!(details.id.as_str(), second);
    assert_eq!(details.message, "Second subject\n\nBody line");
    assert_eq!(details.author.name, "Test User");
    assert_eq!(details.author.email, "test@example.com");
    assert_eq!(details.committer.email, "test@example.com");
    assert_eq!(details.author.time.offset_seconds, 0);
    assert_eq!(details.parents, vec![id(&first)]);
    let file = |path: &str| {
        details
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap_or_else(|| panic!("{path} missing"))
    };
    assert_eq!(details.files.len(), 5);
    assert_eq!(file("added.txt").status, ChangeKind::Added);
    assert_eq!(file("added.txt").additions, 1);
    assert_eq!(file("gone.txt").status, ChangeKind::Deleted);
    assert_eq!(file("gone.txt").deletions, 1);
    assert_eq!(file("keep.txt").status, ChangeKind::Modified);
    assert_eq!(
        (file("keep.txt").additions, file("keep.txt").deletions),
        (2, 1)
    );
    assert_eq!(file("renamed.txt").status, ChangeKind::Renamed);
    assert_eq!(
        file("renamed.txt").old_path.as_deref(),
        Some("rename-me.txt")
    );
    assert_eq!(file("renamed.txt").additions, 1);
    assert!(file("image.bin").is_binary);
}

#[test]
fn describes_a_root_commit() {
    let repo = TestRepo::new();
    let root = repo.commit_file("a.txt", "a\nb\n", "root");
    let details = repo.open().commit_details(&id(&root)).unwrap();
    assert!(details.parents.is_empty());
    assert_eq!(details.files.len(), 1);
    assert_eq!(details.files[0].status, ChangeKind::Added);
    assert_eq!(details.files[0].additions, 2);
}

#[test]
fn describes_a_merge_against_its_first_parent() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit_file("feature.txt", "f\n", "feature");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_file("main.txt", "m\n", "main");
    repo.git(&["merge", "-q", "--no-ff", "-m", "merge", "feature"]);
    let merge = repo.head();
    let details = repo.open().commit_details(&id(&merge)).unwrap();
    assert_eq!(details.parents.len(), 2);
    assert_eq!(details.files.len(), 1);
    assert_eq!(details.files[0].path, "feature.txt");
}

#[test]
fn rejects_unknown_commits() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "root");
    let missing = id("0123456789abcdef0123456789abcdef01234567");
    assert!(matches!(
        repo.open().commit_details(&missing),
        Err(Error::InvalidRevision { .. })
    ));
}
