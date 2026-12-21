use gitrooter_git::{ChangeKind, CommitId, DiffRequest, DiffTarget};

use crate::support::TestRepo;

const LIMIT: usize = 100;
const CONTENTS: &str = "one\ntwo\nthree\nfour\nfive\nsix\n";

fn renamed() -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("old name.txt", CONTENTS, "created");
    repo.commit_file("other.txt", "x\n", "unrelated");
    repo.git(&["mv", "old name.txt", "new.txt"]);
    repo.write("new.txt", &CONTENTS.replace("two", "2"));
    repo.commit("renamed and edited");
    repo.commit_file("new.txt", &CONTENTS.replace("six", "6"), "edited");
    repo
}

#[test]
fn follows_a_file_through_renames() {
    let repo = renamed();
    let history = repo
        .open()
        .file_history(&repo.path, None, "new.txt", LIMIT)
        .unwrap();
    let commits: Vec<_> = history
        .commits
        .iter()
        .map(|commit| {
            (
                commit.subject.as_str(),
                commit.path.as_str(),
                commit.previous_path.as_deref(),
                commit.change,
            )
        })
        .collect();
    assert_eq!(
        commits,
        [
            ("edited", "new.txt", None, ChangeKind::Modified),
            (
                "renamed and edited",
                "new.txt",
                Some("old name.txt"),
                ChangeKind::Renamed
            ),
            ("created", "old name.txt", None, ChangeKind::Added),
        ]
    );
    assert!(!history.has_more);
    assert!(!history.commits[0].author.email.is_empty());
    assert!(history.commits[0].author.time.seconds > 0);
}

#[test]
fn an_uncommitted_rename_keeps_its_history() {
    let repo = renamed();
    repo.git(&["mv", "other.txt", "moved.txt"]);
    repo.git(&["mv", "new.txt", "newest.txt"]);
    let open = repo.open();
    let count = |path: &str| {
        let history = open.file_history(&repo.path, None, path, LIMIT).unwrap();
        history.commits.len()
    };
    assert_eq!(count("newest.txt"), 3);
    assert_eq!(count("moved.txt"), 1);
    repo.write("added.txt", "a\n");
    repo.git(&["add", "added.txt"]);
    assert_eq!(count("added.txt"), 0);
}

#[test]
fn starts_at_a_revision_and_stops_at_the_limit() {
    let repo = renamed();
    let open = repo.open();
    let first: CommitId = repo.git(&["rev-parse", "HEAD~2"]).parse().unwrap();
    let old = open
        .file_history(&repo.path, Some(&first), "old name.txt", LIMIT)
        .unwrap();
    assert_eq!(old.commits.len(), 1);
    let limited = open.file_history(&repo.path, None, "new.txt", 2).unwrap();
    assert_eq!(limited.commits.len(), 2);
    assert!(limited.has_more);
}

#[test]
fn a_linked_worktree_has_its_own_history() {
    let repo = renamed();
    let linked = repo.add_worktree("linked", &["-b", "agent"]);
    std::fs::write(linked.join("new.txt"), "agent\n").unwrap();
    repo.git_in(&linked, &["commit", "-q", "-a", "-m", "by an agent"]);
    let open = repo.open();
    let subject = |folder: &std::path::Path| {
        let history = open.file_history(folder, None, "new.txt", LIMIT).unwrap();
        history.commits[0].subject.clone()
    };
    assert_eq!(subject(&linked), "by an agent");
    assert_eq!(subject(&repo.path), "edited");
}

#[test]
fn a_repository_without_commits_has_no_history() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    let history = repo
        .open()
        .file_history(&repo.path, None, "a.txt", LIMIT)
        .unwrap();
    assert!(history.commits.is_empty());
}

#[test]
fn the_diff_of_a_rename_shows_only_what_changed() {
    let repo = renamed();
    let id: CommitId = repo.git(&["rev-parse", "HEAD~1"]).parse().unwrap();
    let request = DiffRequest {
        path: Some("new.txt".to_owned()),
        original_path: Some("old name.txt".to_owned()),
        ..DiffRequest::new(DiffTarget::Commit(id))
    };
    let diff = repo.open().diff(&request).unwrap();
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.files[0].status, ChangeKind::Renamed);
    assert_eq!((diff.files[0].additions, diff.files[0].deletions), (1, 1));
}
