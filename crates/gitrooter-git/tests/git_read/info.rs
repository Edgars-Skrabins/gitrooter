use gitrooter_git::{Error, Head, Operation, Repository};

use crate::support::{TestRepo, same_path};

#[test]
fn describes_the_main_working_tree() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let info = repo.open().info().unwrap();
    assert!(same_path(info.work_dir.as_deref().unwrap(), &repo.path));
    assert!(same_path(&info.git_dir, &repo.path.join(".git")));
    assert!(same_path(&info.common_dir, &repo.path.join(".git")));
    assert!(!info.is_bare);
    assert!(!info.is_linked_worktree);
    assert_eq!(info.head, Head::Branch("main".to_owned()));
    assert_eq!(info.operation, Operation::None);
}

#[test]
fn opens_from_a_subdirectory() {
    let repo = TestRepo::new();
    repo.commit_file("dir/a.txt", "a\n", "first");
    let info = Repository::open(&repo.path.join("dir"))
        .unwrap()
        .info()
        .unwrap();
    assert!(same_path(info.work_dir.as_deref().unwrap(), &repo.path));
}

#[test]
fn describes_a_linked_worktree() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let worktree = repo.add_worktree("linked", &["-b", "feature"]);
    let info = Repository::open(&worktree).unwrap().info().unwrap();
    assert!(info.is_linked_worktree);
    assert!(same_path(info.work_dir.as_deref().unwrap(), &worktree));
    assert!(same_path(&info.common_dir, &repo.path.join(".git")));
    assert!(!same_path(&info.git_dir, &info.common_dir));
    assert_eq!(info.head, Head::Branch("feature".to_owned()));
}

#[test]
fn lists_paths_even_when_head_cannot_be_read() {
    let repo = TestRepo::new();
    repo.commit_file("dir/a.txt", "a\n", "first");
    let open = Repository::open(&repo.path.join("dir")).unwrap();
    std::fs::write(repo.path.join(".git").join("HEAD"), "garbage\n").unwrap();
    assert!(open.info().is_err());
    let paths = open.paths();
    assert!(same_path(paths.work_dir.as_deref().unwrap(), &repo.path));
    assert!(same_path(&paths.git_dir, &repo.path.join(".git")));
    assert!(same_path(&paths.common_dir, &repo.path.join(".git")));
}

#[test]
fn reports_an_unborn_branch() {
    let repo = TestRepo::new();
    let info = repo.open().info().unwrap();
    assert_eq!(info.head, Head::Unborn("main".to_owned()));
}

#[test]
fn reports_a_detached_head() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    repo.commit_file("a.txt", "b\n", "second");
    repo.git(&["checkout", "-q", "--detach", &first]);
    let info = repo.open().info().unwrap();
    match info.head {
        Head::Detached(id) => assert_eq!(id.as_str(), first),
        other => panic!("unexpected head {other:?}"),
    }
}

#[test]
fn reports_a_bare_repository() {
    let repo = TestRepo::bare();
    let info = repo.open().info().unwrap();
    assert!(info.is_bare);
    assert_eq!(info.work_dir, None);
    assert!(!info.is_linked_worktree);
}

#[test]
fn reports_in_progress_operations() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "base\n", "base");
    repo.git(&["checkout", "-q", "-b", "other"]);
    repo.commit_file("a.txt", "other\n", "other");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_file("a.txt", "main\n", "main");
    repo.git_allow_failure(&["merge", "other"]);
    assert_eq!(repo.open().info().unwrap().operation, Operation::Merge);
    repo.git(&["merge", "--abort"]);
    repo.git_allow_failure(&["cherry-pick", "other"]);
    assert_eq!(repo.open().info().unwrap().operation, Operation::CherryPick);
    repo.git(&["cherry-pick", "--abort"]);
    repo.git_allow_failure(&["rebase", "other"]);
    assert_eq!(repo.open().info().unwrap().operation, Operation::Rebase);
    repo.git(&["rebase", "--abort"]);
    repo.git(&["format-patch", "-1", "-o", "patches", "other"]);
    repo.git_allow_failure(&["am", "patches/0001-other.patch"]);
    assert_eq!(
        repo.open().info().unwrap().operation,
        Operation::PatchSeries
    );
    repo.git(&["am", "--abort"]);
    repo.git(&["bisect", "start"]);
    assert_eq!(repo.open().info().unwrap().operation, Operation::Bisect);
    repo.git(&["bisect", "reset"]);
    assert_eq!(repo.open().info().unwrap().operation, Operation::None);
}

#[test]
fn reports_a_revert_in_progress() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "one\n", "one");
    let second = repo.commit_file("a.txt", "two\n", "two");
    repo.commit_file("a.txt", "three\n", "three");
    repo.git_allow_failure(&["revert", "--no-edit", &second]);
    assert_eq!(repo.open().info().unwrap().operation, Operation::Revert);
}

#[test]
fn rejects_folders_that_are_not_repositories() {
    let repo = TestRepo::new();
    let folder = repo.sibling("plain");
    std::fs::create_dir_all(&folder).unwrap();
    assert!(matches!(
        Repository::open(&folder),
        Err(Error::NotARepository { .. })
    ));
}
