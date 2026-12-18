use gitrooter_git::{Diff, DiffLineKind, Error};

use crate::support::TestRepo;

fn raw_lines(diff: &Diff) -> Vec<(DiffLineKind, Vec<u8>)> {
    diff.files[0].hunks[0]
        .lines
        .iter()
        .map(|line| (line.kind, line.raw.clone()))
        .collect()
}

#[test]
fn shows_untracked_files_as_added_without_touching_the_index() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.write_bytes("dir/new é.txt", b"one\r\ntwo");
    let index = std::fs::read(repo.path.join(".git/index")).unwrap();
    let diff = repo.open().untracked_diff("dir/new é.txt").unwrap();
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.files[0].path(), "dir/new é.txt");
    assert_eq!(diff.files[0].old_path, None);
    assert_eq!(diff.files[0].additions, 2);
    assert_eq!(
        raw_lines(&diff),
        [
            (DiffLineKind::Added, b"one\r".to_vec()),
            (DiffLineKind::Added, b"two".to_vec()),
            (
                DiffLineKind::NoNewline,
                b"No newline at end of file".to_vec()
            ),
        ]
    );
    assert_eq!(std::fs::read(repo.path.join(".git/index")).unwrap(), index);
    assert!(repo.git(&["ls-files", "--", "dir"]).is_empty());
}

#[test]
fn normalises_line_endings_of_untracked_files() {
    for attributes in [false, true] {
        let repo = TestRepo::new();
        if attributes {
            repo.commit_file(".gitattributes", "*.txt text eol=crlf\n", "attributes");
        } else {
            repo.commit_file("a.txt", "a\n", "first");
            repo.git(&["config", "core.autocrlf", "true"]);
        }
        repo.write_bytes("new.txt", b"one\r\ntwo\r\n");
        let diff = repo.open().untracked_diff("new.txt").unwrap();
        assert_eq!(
            raw_lines(&diff),
            [
                (DiffLineKind::Added, b"one".to_vec()),
                (DiffLineKind::Added, b"two".to_vec()),
            ]
        );
    }
}

#[test]
fn handles_empty_binary_and_oversized_untracked_files() {
    let repo = TestRepo::new();
    repo.write_bytes("empty.txt", b"");
    repo.write_bytes("image.png", b"\x89PNG\0\0");
    repo.write_bytes("big.txt", &b"line\n".repeat(1_200_000));
    let mut archive = vec![0u8; 100];
    archive.resize(6 * 1024 * 1024, b'x');
    repo.write_bytes("big.bin", &archive);
    let open = repo.open();
    assert!(
        open.untracked_diff("empty.txt").unwrap().files[0]
            .hunks
            .is_empty()
    );
    assert!(open.untracked_diff("image.png").unwrap().files[0].is_binary);
    let big = open.untracked_diff("big.txt").unwrap();
    assert!(big.files[0].truncated);
    assert!(big.files[0].hunks.is_empty());
    let archive = open.untracked_diff("big.bin").unwrap();
    assert!(archive.files[0].is_binary);
    assert!(!archive.files[0].truncated);
}

#[test]
fn explains_untracked_nested_repositories() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.write("nested/b.txt", "b\n");
    repo.git_in(&repo.path.join("nested"), &["init", "-q"]);
    assert!(matches!(
        repo.open().untracked_diff("nested/"),
        Err(Error::NestedRepository { .. })
    ));
}
