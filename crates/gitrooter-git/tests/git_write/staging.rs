use gitrooter_git::{Error, FileState, FileStatus, Repository};

use crate::support::TestRepo;

const ORIGINAL: &str = "one\ntwo\nthree\nfour\nfive\n";

fn state(repo: &Repository, path: &str) -> Option<(FileState, FileState)> {
    repo.status()
        .unwrap()
        .files
        .into_iter()
        .find(|file: &FileStatus| file.path == path)
        .map(|file| (file.index, file.work_tree))
}

fn two_changes() -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", ORIGINAL, "first");
    repo.write("a.txt", "one\nTWO\nthree\nFOUR\nfive\n");
    repo
}

const SECOND_LINE_PATCH: &str = "diff --git a/a.txt b/a.txt
--- a/a.txt
+++ b/a.txt
@@ -1,5 +1,5 @@
 one
-two
+TWO
 three
 four
 five
";

const FOURTH_LINE_PATCH: &str = "diff --git a/a.txt b/a.txt
--- a/a.txt
+++ b/a.txt
@@ -1,5 +1,5 @@
 one
 TWO
 three
-four
+FOUR
 five
";

#[test]
fn stages_and_unstages_paths() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.commit_file("gone.txt", "g\n", "second");
    repo.write("a.txt", "changed\n");
    repo.write("b.txt", "new\n");
    std::fs::remove_file(repo.path.join("gone.txt")).unwrap();
    let open = repo.open();
    open.stage_paths(&["a.txt", "gone.txt"]).unwrap();
    assert_eq!(
        state(&open, "a.txt"),
        Some((FileState::Modified, FileState::Unmodified))
    );
    assert_eq!(
        state(&open, "gone.txt"),
        Some((FileState::Deleted, FileState::Unmodified))
    );
    assert_eq!(
        state(&open, "b.txt"),
        Some((FileState::Untracked, FileState::Untracked))
    );
    open.unstage_paths(&["a.txt".to_owned()]).unwrap();
    assert_eq!(
        state(&open, "a.txt"),
        Some((FileState::Unmodified, FileState::Modified))
    );
    assert_eq!(
        state(&open, "gone.txt"),
        Some((FileState::Deleted, FileState::Unmodified))
    );
}

#[test]
fn stages_and_unstages_everything() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.write("a.txt", "changed\n");
    repo.write("dir/b.txt", "new\n");
    let open = repo.open();
    open.stage_all().unwrap();
    assert_eq!(
        state(&open, "a.txt"),
        Some((FileState::Modified, FileState::Unmodified))
    );
    assert_eq!(
        state(&open, "dir/b.txt"),
        Some((FileState::Added, FileState::Unmodified))
    );
    open.unstage_all().unwrap();
    assert_eq!(
        state(&open, "a.txt"),
        Some((FileState::Unmodified, FileState::Modified))
    );
    assert_eq!(
        state(&open, "dir/b.txt"),
        Some((FileState::Untracked, FileState::Untracked))
    );
}

#[test]
fn unstages_in_a_repository_without_commits() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    let open = repo.open();
    open.stage_paths(&["a.txt"]).unwrap();
    assert_eq!(
        state(&open, "a.txt"),
        Some((FileState::Added, FileState::Unmodified))
    );
    open.unstage_paths(&["a.txt"]).unwrap();
    assert_eq!(
        state(&open, "a.txt"),
        Some((FileState::Untracked, FileState::Untracked))
    );
    open.stage_all().unwrap();
    open.unstage_all().unwrap();
    assert_eq!(
        state(&open, "a.txt"),
        Some((FileState::Untracked, FileState::Untracked))
    );
}

#[test]
fn ignores_empty_path_lists() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.write("a.txt", "changed\n");
    let open = repo.open();
    let none: [&str; 0] = [];
    open.stage_paths(&none).unwrap();
    open.unstage_paths(&none).unwrap();
    open.discard_paths(&none).unwrap();
    assert_eq!(
        state(&open, "a.txt"),
        Some((FileState::Unmodified, FileState::Modified))
    );
}

#[test]
fn stages_a_single_line_with_a_patch() {
    let repo = two_changes();
    let open = repo.open();
    open.stage_patch(SECOND_LINE_PATCH).unwrap();
    assert_eq!(repo.staged("a.txt"), "one\nTWO\nthree\nfour\nfive");
    assert_eq!(repo.read("a.txt"), "one\nTWO\nthree\nFOUR\nfive\n");
    assert_eq!(
        state(&open, "a.txt"),
        Some((FileState::Modified, FileState::Modified))
    );
    open.unstage_patch(SECOND_LINE_PATCH).unwrap();
    assert_eq!(repo.staged("a.txt"), ORIGINAL.trim_end());
    assert_eq!(repo.read("a.txt"), "one\nTWO\nthree\nFOUR\nfive\n");
}

#[test]
fn recounts_patches_with_stale_line_counts() {
    let repo = two_changes();
    let patch = SECOND_LINE_PATCH.replace("@@ -1,5 +1,5 @@", "@@ -1,9 +1,9 @@");
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(repo.staged("a.txt"), "one\nTWO\nthree\nfour\nfive");
}

#[test]
fn rejects_patches_that_do_not_apply() {
    let repo = two_changes();
    let patch = SECOND_LINE_PATCH.replace("-two", "-missing");
    assert!(repo.open().stage_patch(&patch).is_err());
    assert_eq!(repo.staged("a.txt"), ORIGINAL.trim_end());
}

#[test]
fn discards_a_single_line_with_a_patch() {
    let repo = two_changes();
    repo.open().discard_patch(FOURTH_LINE_PATCH).unwrap();
    assert_eq!(repo.read("a.txt"), "one\nTWO\nthree\nfour\nfive\n");
    assert_eq!(repo.staged("a.txt"), ORIGINAL.trim_end());
}

#[test]
fn discards_tracked_and_untracked_paths() {
    let repo = TestRepo::new();
    repo.commit_file(".gitignore", "*.log\n", "ignore");
    repo.commit_file("a.txt", "a\n", "first");
    repo.commit_file("deleted.txt", "d\n", "second");
    repo.write("a.txt", "changed\n");
    std::fs::remove_file(repo.path.join("deleted.txt")).unwrap();
    repo.write("new.txt", "new\n");
    repo.write("dir/nested/x.txt", "x\n");
    repo.write("dir/debug.log", "log\n");
    repo.write("kept.txt", "kept\n");
    let open = repo.open();
    open.discard_paths(&["a.txt", "deleted.txt", "new.txt", "dir"])
        .unwrap();
    assert_eq!(repo.read("a.txt"), "a\n");
    assert_eq!(repo.read("deleted.txt"), "d\n");
    assert!(!repo.exists("new.txt"));
    assert!(!repo.exists("dir/nested/x.txt"));
    assert!(repo.exists("dir/debug.log"));
    assert!(repo.exists("kept.txt"));
    let files = open.status().unwrap().files;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "kept.txt");
}

fn with_glob_like_name() -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.commit_file("[ab].txt", "glob\n", "second");
    repo.write("a.txt", "precious\n");
    repo.write("[ab].txt", "scratch\n");
    repo.write("b.txt", "untracked\n");
    repo
}

#[test]
fn discards_glob_like_paths_literally() {
    let repo = with_glob_like_name();
    repo.open().discard_paths(&["[ab].txt"]).unwrap();
    assert_eq!(repo.read("[ab].txt"), "glob\n");
    assert_eq!(repo.read("a.txt"), "precious\n");
    assert!(repo.exists("b.txt"));
}

#[test]
fn stages_and_unstages_glob_like_paths_literally() {
    let repo = with_glob_like_name();
    let open = repo.open();
    open.stage_paths(&["[ab].txt"]).unwrap();
    assert_eq!(
        state(&open, "a.txt"),
        Some((FileState::Unmodified, FileState::Modified))
    );
    assert_eq!(
        state(&open, "b.txt"),
        Some((FileState::Untracked, FileState::Untracked))
    );
    open.stage_paths(&["a.txt"]).unwrap();
    open.unstage_paths(&["[ab].txt"]).unwrap();
    assert_eq!(
        state(&open, "a.txt"),
        Some((FileState::Modified, FileState::Unmodified))
    );
    assert_eq!(
        state(&open, "[ab].txt"),
        Some((FileState::Unmodified, FileState::Modified))
    );
}

#[test]
fn waits_for_another_process_to_release_the_index() {
    let repo = two_changes();
    let open = repo.open();
    let lock = repo.path.join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();
    let release = {
        let lock = lock.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            std::fs::remove_file(lock).unwrap();
        })
    };
    open.stage_paths(&["a.txt"]).unwrap();
    release.join().unwrap();
    assert_eq!(
        state(&open, "a.txt"),
        Some((FileState::Modified, FileState::Unmodified))
    );
    std::fs::write(&lock, "").unwrap();
    assert!(open.unstage_paths(&["a.txt"]).is_err());
}

#[test]
fn discards_intent_to_add_files_like_untracked_ones() {
    let repo = TestRepo::new();
    repo.commit_file(".gitignore", "*.log\n", "ignore");
    repo.commit_file("a.txt", "a\n", "first");
    repo.write("a.txt", "changed\n");
    repo.write("new.txt", "new\n");
    repo.write("dir/debug.log", "log\n");
    repo.git(&["add", "--intent-to-add", "new.txt"]);
    repo.git(&["add", "--intent-to-add", "--force", "dir/debug.log"]);
    let open = repo.open();
    assert_eq!(
        state(&open, "new.txt"),
        Some((FileState::Unmodified, FileState::Added))
    );
    open.discard_paths(&["new.txt", "dir/debug.log"]).unwrap();
    assert!(!repo.exists("new.txt"));
    assert!(!repo.exists("dir/debug.log"));
    assert_eq!(state(&open, "new.txt"), None);
    assert_eq!(state(&open, "dir/debug.log"), None);
    assert_eq!(repo.read("a.txt"), "changed\n");
}

#[test]
fn discards_intent_to_add_files_without_commits() {
    let repo = TestRepo::new();
    repo.write("new.txt", "new\n");
    repo.git(&["add", "--intent-to-add", "new.txt"]);
    let open = repo.open();
    open.discard_paths(&["new.txt"]).unwrap();
    assert!(!repo.exists("new.txt"));
    assert!(open.status().unwrap().files.is_empty());
}

#[test]
fn handles_more_paths_than_a_command_line_can_hold() {
    const FILES: usize = 1_000;
    let repo = TestRepo::new();
    let folder = "a-rather-long-folder-name/with-another-one-inside";
    let paths: Vec<String> = (0..FILES)
        .map(|number| format!("{folder}/a-file-with-a-long-name-{number:04}.txt"))
        .collect();
    let (tracked, untracked) = paths.split_at(FILES / 2);
    for path in tracked {
        repo.write(path, "old\n");
    }
    repo.commit("first");
    for path in &paths {
        repo.write(path, "new\n");
    }
    let open = repo.open();
    let staged = || {
        let files = open.status().unwrap().files;
        assert_eq!(files.len(), FILES);
        files
            .iter()
            .filter(|file| file.work_tree == FileState::Unmodified)
            .count()
    };
    open.stage_paths(&paths).unwrap();
    assert_eq!(staged(), FILES);
    open.unstage_paths(&paths).unwrap();
    assert_eq!(staged(), 0);
    open.discard_paths(&paths).unwrap();
    assert!(open.status().unwrap().files.is_empty());
    assert_eq!(repo.read(&tracked[0]), "old\n");
    assert!(!repo.exists(&untracked[0]));
}

fn blocked(repo: &TestRepo, path: &str, blocker: &str) {
    let error = repo.open().discard_paths(&[path]).unwrap_err();
    assert!(
        matches!(&error, Error::InTheWay { blocking, .. } if blocking == blocker),
        "{error:?}"
    );
}

#[test]
fn untracked_files_in_place_of_a_deleted_file_are_kept() {
    let repo = TestRepo::new();
    repo.commit_file("notes.txt", "tracked\n", "first");
    std::fs::remove_file(repo.path.join("notes.txt")).unwrap();
    repo.write("notes.txt/untracked.txt", "precious\n");
    blocked(&repo, "notes.txt", "notes.txt");
    assert_eq!(repo.read("notes.txt/untracked.txt"), "precious\n");
    std::fs::remove_file(repo.path.join("notes.txt/untracked.txt")).unwrap();
    repo.open().discard_paths(&["notes.txt"]).unwrap();
    assert_eq!(repo.read("notes.txt"), "tracked\n");
}

#[test]
fn an_untracked_file_in_place_of_a_folder_is_kept() {
    let repo = TestRepo::new();
    repo.commit_file("d/deep/f", "tracked\n", "first");
    std::fs::remove_dir_all(repo.path.join("d")).unwrap();
    repo.write("d", "precious\n");
    blocked(&repo, "d/deep/f", "d");
    assert_eq!(repo.read("d"), "precious\n");
}

#[test]
fn discarding_nested_repositories_is_refused() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    for name in ["tracked", "untracked"] {
        std::fs::create_dir_all(repo.path.join(name)).unwrap();
        repo.git(&["-C", name, "init", "-q", "-b", "main"]);
        repo.git(&["-C", name, "config", "user.name", "Test User"]);
        repo.git(&["-C", name, "config", "user.email", "test@example.com"]);
        repo.git(&["-C", name, "commit", "-q", "--allow-empty", "-m", "one"]);
    }
    repo.git(&["add", "tracked"]);
    repo.git(&["commit", "-q", "-m", "added a submodule"]);
    repo.git(&[
        "-C",
        "tracked",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "two",
    ]);
    let open = repo.open();
    for path in ["tracked", "untracked/"] {
        assert!(open.status().unwrap().files.iter().any(|f| f.path == path));
        let error = open.discard_paths(&[path]).unwrap_err();
        assert!(
            matches!(error, Error::CannotDiscardRepository { .. }),
            "{path}: {error:?}"
        );
    }
    std::fs::remove_dir_all(repo.path.join("tracked")).unwrap();
    open.discard_paths(&["tracked"]).unwrap();
    assert!(
        open.status()
            .unwrap()
            .files
            .iter()
            .all(|f| f.path != "tracked")
    );
}
