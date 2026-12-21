use gitrooter_git::{Blame, CommitId};

use crate::support::TestRepo;

fn blamed(blame: &Blame) -> Vec<(&str, &str)> {
    blame
        .lines
        .iter()
        .map(|line| {
            let commit = &blame.commits[line.commit];
            let subject = match commit.id {
                Some(_) => commit.subject.as_str(),
                None => "uncommitted",
            };
            (line.text.as_str(), subject)
        })
        .collect()
}

fn edited() -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "one\ntwo\nthree\n", "first");
    repo.commit_file("a.txt", "one\n2\nthree\n", "second");
    repo
}

#[test]
fn names_the_last_commit_of_each_line() {
    let repo = edited();
    repo.write("a.txt", "one\n2\nthree\nfour\n");
    let blame = repo.open().blame(&repo.path, None, "a.txt").unwrap();
    assert_eq!(
        blamed(&blame),
        [
            ("one", "first"),
            ("2", "second"),
            ("three", "first"),
            ("four", "uncommitted"),
        ]
    );
    assert_eq!(blame.commits.len(), 3);
    assert!(!blame.is_binary);
}

#[test]
fn a_line_leads_to_the_version_before_it() {
    let repo = edited();
    repo.git(&["mv", "a.txt", "b c.txt"]);
    repo.commit("moved");
    repo.commit_file("b c.txt", "one\n2\nthird\n", "third");
    let open = repo.open();
    let blame = open.blame(&repo.path, None, "b c.txt").unwrap();
    let (before, path) = blame.commits[blame.lines[1].commit]
        .previous
        .clone()
        .unwrap();
    assert_eq!(path, "a.txt");
    let earlier = open.blame(&repo.path, Some(&before), &path).unwrap();
    assert_eq!(blamed(&earlier)[1], ("two", "first"));
    let first: CommitId = repo.git(&["rev-parse", "HEAD~3"]).parse().unwrap();
    assert_eq!(before, first);
    let first_line = &earlier.commits[earlier.lines[1].commit];
    assert_eq!(first_line.previous, None);
}

#[test]
fn line_endings_are_not_part_of_the_text() {
    let repo = TestRepo::new();
    repo.git(&["config", "core.autocrlf", "false"]);
    repo.commit_file("a.txt", "one\r\n\r\ntwo\r\n", "windows");
    let blame = repo.open().blame(&repo.path, None, "a.txt").unwrap();
    let texts: Vec<_> = blame.lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(texts, ["one", "", "two"]);
}

#[test]
fn binary_files_are_recognised() {
    let repo = TestRepo::new();
    repo.write_bytes("a.bin", b"ab\0cd\nef\n");
    repo.commit("binary");
    assert!(
        repo.open()
            .blame(&repo.path, None, "a.bin")
            .unwrap()
            .is_binary
    );
}
