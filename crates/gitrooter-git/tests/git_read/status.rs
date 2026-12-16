use gitrooter_git::{FileState, FileStatus, Repository};

use crate::support::TestRepo;

fn find<'a>(files: &'a [FileStatus], path: &str) -> &'a FileStatus {
    files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("{path} missing"))
}

#[test]
fn reports_staged_unstaged_untracked_and_renamed_files() {
    let repo = TestRepo::new();
    repo.write("staged.txt", "a\n");
    repo.write("unstaged.txt", "a\n");
    repo.write("both.txt", "a\n");
    repo.write("old name.txt", "content that is long enough\n");
    let head = repo.commit("first");
    repo.write("staged.txt", "b\n");
    repo.write("both.txt", "b\n");
    repo.git(&["add", "staged.txt", "both.txt"]);
    repo.write("both.txt", "c\n");
    repo.write("unstaged.txt", "b\n");
    repo.git(&["mv", "old name.txt", "new name.txt"]);
    repo.write("dir/untracked.txt", "u\n");
    let status = repo.open().status().unwrap();
    assert_eq!(status.branch.as_deref(), Some("main"));
    assert_eq!(
        status.head.as_ref().map(|id| id.as_str()),
        Some(head.as_str())
    );
    assert_eq!(status.upstream, None);
    assert_eq!(status.files.len(), 5);
    let staged = find(&status.files, "staged.txt");
    assert_eq!(
        (staged.index, staged.work_tree),
        (FileState::Modified, FileState::Unmodified)
    );
    let unstaged = find(&status.files, "unstaged.txt");
    assert_eq!(
        (unstaged.index, unstaged.work_tree),
        (FileState::Unmodified, FileState::Modified)
    );
    let both = find(&status.files, "both.txt");
    assert_eq!(
        (both.index, both.work_tree),
        (FileState::Modified, FileState::Modified)
    );
    let renamed = find(&status.files, "new name.txt");
    assert_eq!(renamed.index, FileState::Renamed);
    assert_eq!(renamed.original_path.as_deref(), Some("old name.txt"));
    let untracked = find(&status.files, "dir/untracked.txt");
    assert_eq!(untracked.work_tree, FileState::Untracked);
    assert!(status.files.iter().all(|file| !file.is_conflicted));
}

#[test]
fn reports_conflicts() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "base\n", "base");
    repo.git(&["checkout", "-q", "-b", "other"]);
    repo.commit_file("a.txt", "other\n", "other");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_file("a.txt", "main\n", "main");
    repo.git_allow_failure(&["merge", "other"]);
    let status = repo.open().status().unwrap();
    let file = find(&status.files, "a.txt");
    assert!(file.is_conflicted);
    assert_eq!(
        (file.index, file.work_tree),
        (FileState::Unmerged, FileState::Unmerged)
    );
}

#[test]
fn reports_upstream_tracking() {
    let repo = TestRepo::new();
    let origin = TestRepo::bare();
    repo.git(&["remote", "add", "origin", &origin.path.to_string_lossy()]);
    repo.commit_file("a.txt", "a\n", "first");
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    repo.commit_file("a.txt", "b\n", "second");
    repo.commit_file("a.txt", "c\n", "third");
    let status = repo.open().status().unwrap();
    assert_eq!(status.upstream.as_deref(), Some("origin/main"));
    assert_eq!((status.ahead, status.behind), (2, 0));
}

#[test]
fn reports_unborn_and_detached_heads() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    let unborn = repo.open().status().unwrap();
    assert_eq!(unborn.branch.as_deref(), Some("main"));
    assert_eq!(unborn.head, None);
    assert_eq!(unborn.files.len(), 1);
    repo.commit("first");
    repo.git(&["checkout", "-q", "--detach"]);
    let detached = repo.open().status().unwrap();
    assert_eq!(detached.branch, None);
    assert!(detached.head.is_some());
}

#[test]
fn reports_status_of_a_linked_worktree() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let worktree = repo.add_worktree("linked", &["-b", "agent"]);
    std::fs::write(worktree.join("a.txt"), "changed\n").unwrap();
    std::fs::write(worktree.join("new.txt"), "new\n").unwrap();
    let status = Repository::open(&worktree).unwrap().status().unwrap();
    assert_eq!(status.branch.as_deref(), Some("agent"));
    assert_eq!(status.files.len(), 2);
    assert!(repo.open().status().unwrap().files.is_empty());
}

#[test]
fn fails_without_a_working_tree() {
    let repo = TestRepo::bare();
    assert!(repo.open().status().is_err());
}
