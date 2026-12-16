use gitrooter_git::{ChangeKind, DiffLineKind, DiffRequest, DiffTarget, FileDiff, Repository};

use crate::support::TestRepo;

fn find<'a>(files: &'a [FileDiff], path: &str) -> &'a FileDiff {
    files
        .iter()
        .find(|file| file.path() == path)
        .unwrap_or_else(|| panic!("{path} missing"))
}

fn working_tree(staged: bool) -> DiffRequest {
    DiffRequest::new(DiffTarget::WorkingTree { staged })
}

#[test]
fn diffs_unstaged_and_staged_changes() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "one\ntwo\nthree\n", "first");
    repo.write("a.txt", "one\nTWO\nthree\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "one\nTWO\nthree\nfour\n");
    let opened = repo.open();
    let staged = opened.diff(&working_tree(true)).unwrap();
    assert_eq!(staged.files.len(), 1);
    let file = &staged.files[0];
    assert_eq!(file.status, ChangeKind::Modified);
    assert_eq!(file.old_path.as_deref(), Some("a.txt"));
    assert_eq!(file.new_path.as_deref(), Some("a.txt"));
    assert_eq!((file.additions, file.deletions), (1, 1));
    let hunk = &file.hunks[0];
    assert_eq!((hunk.old_start, hunk.old_lines), (1, 3));
    assert_eq!((hunk.new_start, hunk.new_lines), (1, 3));
    let kinds: Vec<DiffLineKind> = hunk.lines.iter().map(|line| line.kind).collect();
    assert_eq!(
        kinds,
        vec![
            DiffLineKind::Context,
            DiffLineKind::Removed,
            DiffLineKind::Added,
            DiffLineKind::Context
        ]
    );
    assert_eq!(hunk.lines[1].text, "two");
    assert_eq!(hunk.lines[1].old_line, Some(2));
    assert_eq!(hunk.lines[2].text, "TWO");
    assert_eq!(hunk.lines[2].new_line, Some(2));
    let unstaged = opened.diff(&working_tree(false)).unwrap();
    let file = &unstaged.files[0];
    assert_eq!((file.additions, file.deletions), (1, 0));
    let added = file.hunks[0]
        .lines
        .iter()
        .find(|line| line.kind == DiffLineKind::Added)
        .unwrap();
    assert_eq!(added.text, "four");
    assert_eq!(added.new_line, Some(4));
}

#[test]
fn diffs_a_commit_with_renames_binaries_and_missing_newlines() {
    let repo = TestRepo::new();
    repo.write("old.txt", "alpha\nbeta\ngamma\ndelta\nepsilon\n");
    repo.write_bytes("data.bin", &[0, 1, 2]);
    repo.commit("first");
    repo.git(&["mv", "old.txt", "new.txt"]);
    repo.write("new.txt", "alpha\nbeta\ngamma\ndelta\nepsilon\nzeta");
    repo.write_bytes("data.bin", &[0, 4, 5]);
    repo.write("created.txt", "created\n");
    let id = repo.commit("second");
    let diff = repo
        .open()
        .diff(&DiffRequest::new(DiffTarget::Commit(id.parse().unwrap())))
        .unwrap();
    assert_eq!(diff.files.len(), 3);
    let renamed = find(&diff.files, "new.txt");
    assert_eq!(renamed.status, ChangeKind::Renamed);
    assert_eq!(renamed.old_path.as_deref(), Some("old.txt"));
    assert!(
        renamed.hunks[0]
            .lines
            .iter()
            .any(|line| line.kind == DiffLineKind::NoNewline)
    );
    let binary = find(&diff.files, "data.bin");
    assert!(binary.is_binary);
    assert!(binary.hunks.is_empty());
    let created = find(&diff.files, "created.txt");
    assert_eq!(created.status, ChangeKind::Added);
    assert_eq!(created.old_path, None);
}

#[test]
fn diffs_root_and_merge_commits() {
    let repo = TestRepo::new();
    let root = repo.commit_file("a.txt", "a\n", "root");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit_file("feature.txt", "f\n", "feature");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_file("main.txt", "m\n", "main");
    repo.git(&["merge", "-q", "--no-ff", "-m", "merge", "feature"]);
    let merge = repo.head();
    let opened = repo.open();
    let root_diff = opened
        .diff(&DiffRequest::new(DiffTarget::Commit(root.parse().unwrap())))
        .unwrap();
    assert_eq!(root_diff.files.len(), 1);
    assert_eq!(root_diff.files[0].status, ChangeKind::Added);
    let merge_diff = opened
        .diff(&DiffRequest::new(DiffTarget::Commit(
            merge.parse().unwrap(),
        )))
        .unwrap();
    assert_eq!(merge_diff.files.len(), 1);
    assert_eq!(merge_diff.files[0].path(), "feature.txt");
}

#[test]
fn diffs_a_range_from_the_merge_base() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit_file("feature.txt", "f\n", "feature");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_file("main.txt", "m\n", "main moves on");
    let diff = repo
        .open()
        .diff(&DiffRequest::new(DiffTarget::Range {
            base: "main".to_owned(),
            head: "feature".to_owned(),
        }))
        .unwrap();
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.files[0].path(), "feature.txt");
    assert_eq!(diff.files[0].status, ChangeKind::Added);
}

#[test]
fn diffs_a_base_branch_against_the_working_tree() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "base");
    let worktree = repo.add_worktree("linked", &["-b", "agent"]);
    repo.commit_file("main.txt", "m\n", "main moves on");
    std::fs::write(worktree.join("committed.txt"), "c\n").unwrap();
    repo.git_in(&worktree, &["add", "committed.txt"]);
    repo.git_in(&worktree, &["commit", "-q", "-m", "agent work"]);
    std::fs::write(worktree.join("a.txt"), "uncommitted\n").unwrap();
    let diff = Repository::open(&worktree)
        .unwrap()
        .diff(&DiffRequest::new(DiffTarget::RangeWorkingTree {
            base: "main".to_owned(),
        }))
        .unwrap();
    let paths: Vec<&str> = diff.files.iter().map(FileDiff::path).collect();
    assert_eq!(paths, vec!["a.txt", "committed.txt"]);
}

#[test]
fn filters_by_path_and_honours_options() {
    let repo = TestRepo::new();
    let lines: String = (1..=20).map(|n| format!("line {n}\n")).collect();
    repo.write("a.txt", &lines);
    repo.write("b.txt", "b\n");
    repo.commit("first");
    repo.write("a.txt", &lines.replace("line 10\n", "line  10\n"));
    repo.write("b.txt", "changed\n");
    let opened = repo.open();
    let mut request = working_tree(false);
    request.path = Some("a.txt".to_owned());
    let filtered = opened.diff(&request).unwrap();
    assert_eq!(filtered.files.len(), 1);
    assert_eq!(filtered.files[0].path(), "a.txt");
    assert_eq!(filtered.files[0].hunks[0].lines.len(), 8);
    request.context_lines = 1;
    let narrow = opened.diff(&request).unwrap();
    assert_eq!(narrow.files[0].hunks[0].lines.len(), 4);
    request.ignore_whitespace = true;
    let ignored = opened.diff(&request).unwrap();
    assert!(ignored.files.iter().all(|file| file.hunks.is_empty()));
}

#[test]
fn reports_conflicted_files() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "base\n", "base");
    repo.git(&["checkout", "-q", "-b", "other"]);
    repo.commit_file("a.txt", "other\n", "other");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_file("a.txt", "main\n", "main");
    repo.git_allow_failure(&["merge", "other"]);
    let diff = repo.open().diff(&working_tree(false)).unwrap();
    let file = find(&diff.files, "a.txt");
    assert_eq!(file.status, ChangeKind::Unmerged);
    assert!(
        file.hunks[0]
            .lines
            .iter()
            .any(|line| line.text.starts_with("<<<<<<<"))
    );
}

#[test]
fn truncates_huge_file_diffs() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let big: String = (0..25_000).map(|n| format!("{n}\n")).collect();
    repo.write("a.txt", &big);
    let diff = repo.open().diff(&working_tree(false)).unwrap();
    assert!(diff.files[0].truncated);
    assert!(diff.files[0].hunks.is_empty());
    assert_eq!(diff.files[0].additions, 25_000);
}

#[test]
fn returns_an_empty_diff_for_a_clean_tree() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    assert!(
        repo.open()
            .diff(&working_tree(false))
            .unwrap()
            .files
            .is_empty()
    );
}

#[test]
fn filters_by_glob_like_paths_literally() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.commit_file("[ab].txt", "glob\n", "second");
    repo.write("a.txt", "changed a\n");
    repo.write("[ab].txt", "changed glob\n");
    let mut request = working_tree(false);
    request.path = Some("[ab].txt".to_owned());
    let diff = repo.open().diff(&request).unwrap();
    let paths: Vec<&str> = diff.files.iter().map(FileDiff::path).collect();
    assert_eq!(paths, vec!["[ab].txt"]);
}

#[test]
fn rejects_option_like_revisions() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let opened = repo.open();
    for target in [
        DiffTarget::Range {
            base: "--output=x".to_owned(),
            head: "main".to_owned(),
        },
        DiffTarget::RangeWorkingTree {
            base: "--output=x".to_owned(),
        },
    ] {
        let error = opened.diff(&DiffRequest::new(target)).unwrap_err();
        assert!(
            matches!(error, gitrooter_git::Error::InvalidRefName { .. }),
            "{error:?}"
        );
    }
    assert!(!repo.path.join("x").exists());
}

#[test]
fn ignores_textconv_drivers_and_marks_whitespace_insensitive_diffs() {
    let repo = TestRepo::new();
    repo.git(&["config", "diff.shout.textconv", "sed s/^/CONVERTED/"]);
    repo.commit_file(".gitattributes", "*.txt diff=shout\n", "attributes");
    repo.commit_file("a.txt", "one\n", "first");
    repo.write("a.txt", "one\ntwo\n");
    let opened = repo.open();
    let diff = opened.diff(&working_tree(false)).unwrap();
    let file = find(&diff.files, "a.txt");
    assert!(!file.ignores_whitespace);
    let texts: Vec<&str> = file.hunks[0]
        .lines
        .iter()
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(texts, vec!["one", "two"]);
    let mut request = working_tree(false);
    request.ignore_whitespace = true;
    let diff = opened.diff(&request).unwrap();
    assert!(find(&diff.files, "a.txt").ignores_whitespace);
}
