use std::sync::Arc;

use gitrooter_git::{ChangeKind, Diff, DiffLineKind, FileDiff, Hunk, Repository};

use crate::diff_view::{
    HunkRef, LineRef, LineSelection, PatchDirection, PatchError, build_patch, hunk_patch,
};
use crate::windows::repository::changes::diff_load::DiffLoad;
use crate::windows::repository::changes::file_list::ChangeArea;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PatchOperation {
    Stage,
    Unstage,
    Discard,
}

const ALL: [PatchOperation; 3] = [
    PatchOperation::Stage,
    PatchOperation::Unstage,
    PatchOperation::Discard,
];

impl PatchOperation {
    pub fn id(self) -> &'static str {
        match self {
            PatchOperation::Stage => "stage",
            PatchOperation::Unstage => "unstage",
            PatchOperation::Discard => "discard",
        }
    }

    pub fn from_id(id: &str) -> Option<PatchOperation> {
        ALL.into_iter().find(|operation| operation.id() == id)
    }

    pub fn direction(self) -> PatchDirection {
        match self {
            PatchOperation::Stage => PatchDirection::Forward,
            PatchOperation::Unstage | PatchOperation::Discard => PatchDirection::Reverse,
        }
    }

    pub fn hunk_text(self) -> &'static str {
        match self {
            PatchOperation::Stage => "Stage hunk",
            PatchOperation::Unstage => "Unstage hunk",
            PatchOperation::Discard => "Discard hunk",
        }
    }

    pub fn lines_text(self, count: usize) -> String {
        let verb = match self {
            PatchOperation::Stage => "Stage",
            PatchOperation::Unstage => "Unstage",
            PatchOperation::Discard => "Discard",
        };
        match count {
            1 => format!("{verb} 1 line"),
            count => format!("{verb} {count} lines"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PatchOperation::Stage => "Stage",
            PatchOperation::Unstage => "Unstage",
            PatchOperation::Discard => "Discard",
        }
    }

    pub fn is_destructive(self) -> bool {
        self == PatchOperation::Discard
    }

    fn apply(self, repository: &Repository, patch: &[u8]) -> gitrooter_git::Result<()> {
        match self {
            PatchOperation::Stage => repository.stage_patch(patch),
            PatchOperation::Unstage => repository.unstage_patch(patch),
            PatchOperation::Discard => repository.discard_patch(patch),
        }
    }
}

pub struct PreparedPatch {
    load: DiffLoad,
    diff: Arc<Diff>,
    selection: LineSelection,
    operation: PatchOperation,
    patch: Vec<u8>,
}

impl PreparedPatch {
    pub fn new(
        load: DiffLoad,
        diff: Arc<Diff>,
        selection: LineSelection,
        operation: PatchOperation,
    ) -> Result<PreparedPatch, PatchError> {
        let file = diff
            .files
            .get(selection.file())
            .ok_or(PatchError::NothingSelected)?;
        let patch = build(load.area, file, &selection, operation)?;
        Ok(PreparedPatch {
            load,
            diff,
            selection,
            operation,
            patch,
        })
    }

    pub fn apply(&self, repository: &Repository) -> gitrooter_git::Result<()> {
        if let Some(shown) = self.diff.files.get(self.selection.file()) {
            self.load
                .ensure_unchanged(repository, shown, &self.selection)?;
        }
        self.operation.apply(repository, &self.patch)
    }
}

pub fn operations(area: ChangeArea) -> &'static [PatchOperation] {
    match area {
        ChangeArea::Unstaged => &[PatchOperation::Stage, PatchOperation::Discard],
        ChangeArea::Staged => &[PatchOperation::Unstage],
        ChangeArea::Conflicted => &[],
    }
}

pub fn blocked_reason(area: ChangeArea, file: &FileDiff) -> Option<&'static str> {
    if area == ChangeArea::Conflicted || file.status == ChangeKind::Unmerged {
        Some("Resolve the conflict, then mark the file resolved.")
    } else if file.ignores_whitespace {
        Some(
            "Whitespace changes are hidden, so hunks and lines cannot be staged or discarded. Turn off Ignore whitespace to use them.",
        )
    } else if file.is_binary {
        Some("Binary files are staged as a whole.")
    } else if file.truncated {
        Some("This diff is too large to stage by line.")
    } else {
        None
    }
}

pub fn hunk_selection(file: &FileDiff, hunk: HunkRef) -> Option<LineSelection> {
    file.hunks
        .get(hunk.hunk)
        .map(|lines| LineSelection::whole_hunk(hunk, lines))
}

fn build(
    area: ChangeArea,
    file: &FileDiff,
    selection: &LineSelection,
    operation: PatchOperation,
) -> Result<Vec<u8>, PatchError> {
    if area == ChangeArea::Unstaged
        && operation == PatchOperation::Stage
        && file.status == ChangeKind::Added
        && !file.ignores_whitespace
        && !covers_every_change(file, selection)
    {
        let partial = new_file_part(file, selection).ok_or(PatchError::NothingSelected)?;
        return hunk_patch(
            &partial,
            HunkRef { file: 0, hunk: 0 },
            PatchDirection::Forward,
        );
    }
    build_patch(file, selection, operation.direction())
}

fn covers_every_change(file: &FileDiff, selection: &LineSelection) -> bool {
    changes(file).all(|line| {
        selection.contains(LineRef {
            file: selection.file(),
            ..line
        })
    })
}

fn changes(file: &FileDiff) -> impl Iterator<Item = LineRef> + '_ {
    file.hunks
        .iter()
        .enumerate()
        .flat_map(|(hunk_index, hunk)| {
            hunk.lines
                .iter()
                .enumerate()
                .filter(|(_, line)| {
                    matches!(line.kind, DiffLineKind::Added | DiffLineKind::Removed)
                })
                .map(move |(line, _)| LineRef {
                    file: 0,
                    hunk: hunk_index,
                    line,
                })
        })
}

fn new_file_part(file: &FileDiff, selection: &LineSelection) -> Option<FileDiff> {
    let mut lines = Vec::new();
    for (hunk_index, hunk) in file.hunks.iter().enumerate() {
        let mut kept = false;
        for (line_index, line) in hunk.lines.iter().enumerate() {
            let selected = selection.contains(LineRef {
                file: selection.file(),
                hunk: hunk_index,
                line: line_index,
            });
            match line.kind {
                DiffLineKind::Added if selected => {
                    lines.push(line.clone());
                    kept = true;
                }
                DiffLineKind::NoNewline if kept => lines.push(line.clone()),
                _ => kept = false,
            }
        }
    }
    let count = lines
        .iter()
        .filter(|line| line.kind == DiffLineKind::Added)
        .count();
    if count == 0 {
        return None;
    }
    Some(FileDiff {
        additions: count,
        deletions: 0,
        hunks: vec![Hunk {
            header: format!("@@ -0,0 +1,{count} @@"),
            old_start: 0,
            old_lines: 0,
            new_start: 1,
            new_lines: count,
            lines,
        }],
        ..file.clone()
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::process::Command;

    use gitrooter_git::{Error, GitCli};
    use tempfile::TempDir;

    use super::*;
    use crate::DiffViewSide;
    use crate::diff_view::DiffViewController;
    use crate::windows::repository::changes::file_list::{ChangeStatus, FileChange};

    struct Fixture {
        dir: TempDir,
        path: PathBuf,
    }

    impl Fixture {
        fn new() -> Fixture {
            let dir = TempDir::new().unwrap();
            let path = dir.path().join("repo");
            std::fs::create_dir_all(&path).unwrap();
            let fixture = Fixture { dir, path };
            fixture.git(&["init", "-q", "-b", "main"]);
            for (key, value) in [
                ("user.name", "Test User"),
                ("user.email", "test@example.com"),
                ("core.autocrlf", "false"),
                ("commit.gpgsign", "false"),
            ] {
                fixture.git(&["config", key, value]);
            }
            fixture
        }

        fn global(&self) -> PathBuf {
            self.dir.path().join("global.gitconfig")
        }

        fn git(&self, args: &[&str]) -> Vec<u8> {
            let output = Command::new("git")
                .current_dir(&self.path)
                .args(args)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", self.global())
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            output.stdout
        }

        fn open(&self) -> Repository {
            let cli = GitCli::locate()
                .unwrap()
                .with_env("GIT_CONFIG_GLOBAL", self.global())
                .with_env("GIT_CONFIG_NOSYSTEM", "1");
            Repository::open_with_cli(&self.path, cli).unwrap()
        }

        fn write(&self, path: &str, contents: &[u8]) {
            let full = self.path.join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, contents).unwrap();
        }

        fn commit(&self, path: &str, contents: &[u8]) {
            self.write(path, contents);
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", "commit"]);
        }

        fn cached(&self) -> Vec<u8> {
            self.git(&["diff", "--cached", "--no-color"])
        }

        fn load(&self, area: ChangeArea, path: &str) -> DiffLoad {
            let untracked = area == ChangeArea::Unstaged && self.untracked(path);
            DiffLoad {
                area,
                file: FileChange {
                    path: path.to_owned(),
                    original_path: None,
                    status: if untracked {
                        ChangeStatus::Untracked
                    } else {
                        ChangeStatus::Modified
                    },
                },
                context_lines: 3,
                ignore_whitespace: false,
            }
        }

        fn diff(&self, area: ChangeArea, path: &str) -> Diff {
            self.load(area, path).load(&self.open()).unwrap()
        }

        fn prepare_hunk(
            &self,
            area: ChangeArea,
            path: &str,
            hunk: usize,
            operation: PatchOperation,
        ) -> PreparedPatch {
            let load = self.load(area, path);
            let diff = load.load(&self.open()).unwrap();
            let selection = hunk_selection(&diff.files[0], HunkRef { file: 0, hunk }).unwrap();
            PreparedPatch::new(load, Arc::new(diff), selection, operation).unwrap()
        }

        fn untracked(&self, path: &str) -> bool {
            self.git(&["ls-files", "--", path]).is_empty()
        }
    }

    fn changed_lines(output: &[u8]) -> Vec<String> {
        String::from_utf8_lossy(output)
            .lines()
            .filter(|line| {
                (line.starts_with('+') && !line.starts_with("+++"))
                    || (line.starts_with('-') && !line.starts_with("---"))
            })
            .map(str::to_owned)
            .collect()
    }

    fn row_of(controller: &DiffViewController, text: &str) -> usize {
        let rows = controller.rows();
        (0..slint::Model::row_count(&rows))
            .find(|row| {
                let data = slint::Model::row_data(&rows, *row).unwrap();
                data.left.text == text && data.kind == crate::DiffViewRowKind::Line
            })
            .unwrap_or_else(|| panic!("no row shows {text:?}"))
    }

    fn apply_lines(
        fixture: &Fixture,
        area: ChangeArea,
        path: &str,
        range: (&str, &str),
        operation: PatchOperation,
    ) {
        let load = fixture.load(area, path);
        let diff = Arc::new(load.load(&fixture.open()).unwrap());
        let controller = DiffViewController::new();
        controller.set_diff(Arc::clone(&diff));
        controller.press(row_of(&controller, range.0), DiffViewSide::Both, false);
        controller.press(row_of(&controller, range.1), DiffViewSide::Both, true);
        let selection = controller.selection().unwrap();
        PreparedPatch::new(load, diff, selection, operation)
            .unwrap()
            .apply(&fixture.open())
            .unwrap();
    }

    #[test]
    fn stages_a_single_line_through_the_view_path() {
        let fixture = Fixture::new();
        fixture.commit("a.txt", b"one\ntwo\nthree\n");
        fixture.write("a.txt", b"one\nTWO\nthree\nfour\n");
        apply_lines(
            &fixture,
            ChangeArea::Unstaged,
            "a.txt",
            ("four", "four"),
            PatchOperation::Stage,
        );
        assert_eq!(changed_lines(&fixture.cached()), vec!["+four"]);
        assert_eq!(
            std::fs::read(fixture.path.join("a.txt")).unwrap(),
            b"one\nTWO\nthree\nfour\n"
        );
    }

    #[test]
    fn stages_one_line_of_a_crlf_file_with_a_non_ascii_name() {
        let fixture = Fixture::new();
        fixture.commit("dossier/café.txt", b"un\r\ndeux\r\ntrois\r\n");
        fixture.write("dossier/café.txt", b"un\r\nDEUX\r\ntrois\r\nquatre\r\n");
        apply_lines(
            &fixture,
            ChangeArea::Unstaged,
            "dossier/café.txt",
            ("quatre", "quatre"),
            PatchOperation::Stage,
        );
        assert_eq!(
            fixture.git(&["show", ":dossier/café.txt"]),
            b"un\r\ndeux\r\ntrois\r\nquatre\r\n"
        );
    }

    #[test]
    fn stages_part_of_an_untracked_file() {
        let fixture = Fixture::new();
        fixture.commit("base.txt", b"base\n");
        fixture.write("notes é.txt", b"a\r\nb\r\nc");
        apply_lines(
            &fixture,
            ChangeArea::Unstaged,
            "notes é.txt",
            ("b", "c"),
            PatchOperation::Stage,
        );
        assert_eq!(fixture.git(&["show", ":notes é.txt"]), b"b\r\nc");
        let fixture = Fixture::new();
        fixture.commit("base.txt", b"base\n");
        fixture.write("new.txt", b"a\nb\nc\n");
        apply_lines(
            &fixture,
            ChangeArea::Unstaged,
            "new.txt",
            ("b", "b"),
            PatchOperation::Stage,
        );
        assert_eq!(fixture.git(&["show", ":new.txt"]), b"b\n");
        assert_eq!(
            std::fs::read(fixture.path.join("new.txt")).unwrap(),
            b"a\nb\nc\n"
        );
    }

    #[test]
    fn stages_and_discards_whole_untracked_hunks() {
        let fixture = Fixture::new();
        fixture.commit("base.txt", b"base\n");
        fixture.write("new.txt", b"a\nb\n");
        fixture
            .prepare_hunk(ChangeArea::Unstaged, "new.txt", 0, PatchOperation::Stage)
            .apply(&fixture.open())
            .unwrap();
        assert_eq!(fixture.git(&["show", ":new.txt"]), b"a\nb\n");
        fixture.git(&["reset", "-q"]);
        fixture
            .prepare_hunk(ChangeArea::Unstaged, "new.txt", 0, PatchOperation::Discard)
            .apply(&fixture.open())
            .unwrap();
        assert!(!fixture.path.join("new.txt").exists());
    }

    #[test]
    fn discards_one_line_of_an_untracked_file() {
        let fixture = Fixture::new();
        fixture.commit("base.txt", b"base\n");
        fixture.write("new.txt", b"a\nb\nc\n");
        apply_lines(
            &fixture,
            ChangeArea::Unstaged,
            "new.txt",
            ("b", "b"),
            PatchOperation::Discard,
        );
        assert_eq!(
            std::fs::read(fixture.path.join("new.txt")).unwrap(),
            b"a\nc\n"
        );
        assert!(fixture.cached().is_empty());
    }

    #[test]
    fn unstages_a_line_and_discards_a_hunk() {
        let fixture = Fixture::new();
        fixture.commit("a.txt", b"1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n");
        fixture.write("a.txt", b"1\nTWO\n3\n4\n5\n6\n7\n8\nNINE\n10\n");
        fixture.git(&["add", "a.txt"]);
        apply_lines(
            &fixture,
            ChangeArea::Staged,
            "a.txt",
            ("9", "NINE"),
            PatchOperation::Unstage,
        );
        assert_eq!(changed_lines(&fixture.cached()), vec!["-2", "+TWO"]);
        fixture
            .prepare_hunk(ChangeArea::Unstaged, "a.txt", 0, PatchOperation::Discard)
            .apply(&fixture.open())
            .unwrap();
        assert_eq!(
            std::fs::read(fixture.path.join("a.txt")).unwrap(),
            b"1\nTWO\n3\n4\n5\n6\n7\n8\n9\n10\n"
        );
    }

    const BLOCK: &str = "start\nkeep 1\nkeep 2\nkeep 3\nedit me\nkeep 4\nkeep 5\nkeep 6\nend\n";

    fn two_identical_edits() -> (Fixture, String) {
        let filler: String = (0..10).map(|line| format!("filler {line}\n")).collect();
        let original = format!("{BLOCK}{filler}{BLOCK}");
        let edited = original.replace("edit me", "edited");
        let fixture = Fixture::new();
        fixture.commit("a.txt", original.as_bytes());
        fixture.write("a.txt", edited.as_bytes());
        (fixture, edited)
    }

    #[test]
    fn refuses_to_discard_a_hunk_that_moved() {
        let (fixture, edited) = two_identical_edits();
        let patch = fixture.prepare_hunk(ChangeArea::Unstaged, "a.txt", 1, PatchOperation::Discard);
        let inserted: String = (0..19).map(|line| format!("inserted {line}\n")).collect();
        let moved = format!("{inserted}{edited}");
        fixture.write("a.txt", moved.as_bytes());
        let error = patch.apply(&fixture.open()).unwrap_err();
        assert!(matches!(error, Error::DiffChanged { .. }), "{error:?}");
        assert_eq!(
            std::fs::read(fixture.path.join("a.txt")).unwrap(),
            moved.as_bytes()
        );
        let patch = fixture.prepare_hunk(ChangeArea::Unstaged, "a.txt", 1, PatchOperation::Discard);
        patch.apply(&fixture.open()).unwrap();
        let expected = {
            let last = moved.rfind("edited").unwrap();
            format!("{}edit me{}", &moved[..last], &moved[last + 6..])
        };
        assert_eq!(
            std::fs::read(fixture.path.join("a.txt")).unwrap(),
            expected.as_bytes()
        );
    }

    #[test]
    fn refuses_to_stage_or_unstage_hunks_that_changed() {
        let (fixture, edited) = two_identical_edits();
        let stage = fixture.prepare_hunk(ChangeArea::Unstaged, "a.txt", 1, PatchOperation::Stage);
        fixture.write("a.txt", edited.replace("edited", "edited twice").as_bytes());
        let error = stage.apply(&fixture.open()).unwrap_err();
        assert!(matches!(error, Error::DiffChanged { .. }), "{error:?}");
        assert!(fixture.cached().is_empty());
        fixture.git(&["add", "a.txt"]);
        let unstage = fixture.prepare_hunk(ChangeArea::Staged, "a.txt", 1, PatchOperation::Unstage);
        fixture.write("a.txt", format!("first\n{edited}").as_bytes());
        fixture.git(&["add", "a.txt"]);
        let staged = fixture.cached();
        let error = unstage.apply(&fixture.open()).unwrap_err();
        assert!(matches!(error, Error::DiffChanged { .. }), "{error:?}");
        assert_eq!(fixture.cached(), staged);
    }

    #[test]
    fn refuses_to_change_files_that_are_gone() {
        let fixture = Fixture::new();
        fixture.commit("base.txt", b"base\n");
        fixture.write("new.txt", b"a\nb\n");
        let patch = fixture.prepare_hunk(ChangeArea::Unstaged, "new.txt", 0, PatchOperation::Stage);
        std::fs::remove_file(fixture.path.join("new.txt")).unwrap();
        let error = patch.apply(&fixture.open()).unwrap_err();
        assert!(matches!(error, Error::DiffChanged { .. }), "{error:?}");
    }

    #[test]
    fn stages_parts_of_new_crlf_files_like_git_add_would() {
        for attributes in [false, true] {
            let fixture = Fixture::new();
            if attributes {
                fixture.commit(".gitattributes", b"*.txt text eol=crlf\n");
            } else {
                fixture.commit("base.txt", b"base\n");
                fixture.git(&["config", "core.autocrlf", "true"]);
            }
            fixture.write("new.txt", b"a\r\nb\r\nc\r\n");
            apply_lines(
                &fixture,
                ChangeArea::Unstaged,
                "new.txt",
                ("b", "c"),
                PatchOperation::Stage,
            );
            assert_eq!(fixture.git(&["show", ":new.txt"]), b"b\nc\n");
            fixture.git(&["reset", "-q"]);
            apply_lines(
                &fixture,
                ChangeArea::Unstaged,
                "new.txt",
                ("b", "b"),
                PatchOperation::Discard,
            );
            assert_eq!(
                std::fs::read(fixture.path.join("new.txt")).unwrap(),
                b"a\r\nc\r\n"
            );
        }
    }

    #[test]
    fn refuses_to_stage_a_diff_that_ignores_whitespace() {
        let fixture = Fixture::new();
        fixture.commit("a.txt", b"a\nb\n");
        fixture.write("a.txt", b"a \nc\n");
        let mut load = fixture.load(ChangeArea::Unstaged, "a.txt");
        load.ignore_whitespace = true;
        let diff = load.load(&fixture.open()).unwrap();
        let file = &diff.files[0];
        assert!(blocked_reason(ChangeArea::Unstaged, file).is_some());
        let selection = hunk_selection(file, HunkRef { file: 0, hunk: 0 }).unwrap();
        assert_eq!(
            build(
                ChangeArea::Unstaged,
                file,
                &selection,
                PatchOperation::Stage
            ),
            Err(PatchError::IgnoresWhitespace)
        );
    }

    #[test]
    fn maps_areas_to_operations() {
        assert_eq!(
            operations(ChangeArea::Unstaged),
            [PatchOperation::Stage, PatchOperation::Discard]
        );
        assert_eq!(operations(ChangeArea::Staged), [PatchOperation::Unstage]);
        assert!(operations(ChangeArea::Conflicted).is_empty());
        for operation in ALL {
            assert_eq!(PatchOperation::from_id(operation.id()), Some(operation));
        }
        assert_eq!(PatchOperation::Stage.lines_text(1), "Stage 1 line");
        assert_eq!(PatchOperation::Discard.lines_text(3), "Discard 3 lines");
        assert_eq!(PatchOperation::Unstage.direction(), PatchDirection::Reverse);
        assert!(PatchOperation::Discard.is_destructive());
    }

    #[test]
    fn explains_why_lines_cannot_be_staged() {
        let fixture = Fixture::new();
        fixture.write("a.png", b"\0\0");
        fixture.write("a.txt", b"a\n");
        let diff = fixture.diff(ChangeArea::Unstaged, "a.png");
        assert_eq!(
            blocked_reason(ChangeArea::Unstaged, &diff.files[0]),
            Some("Binary files are staged as a whole.")
        );
        let diff = fixture.diff(ChangeArea::Unstaged, "a.txt");
        assert_eq!(blocked_reason(ChangeArea::Unstaged, &diff.files[0]), None);
        assert!(blocked_reason(ChangeArea::Conflicted, &diff.files[0]).is_some());
    }
}
