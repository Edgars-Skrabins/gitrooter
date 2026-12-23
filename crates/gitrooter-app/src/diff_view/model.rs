use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use gitrooter_git::{ChangeKind, Diff, DiffLine, DiffLineKind, FileDiff, Hunk};

use crate::diff_view::line_endings::{LineEndingChange, line_ending_change};
use crate::diff_view::pairing::{HunkBlock, change_rows, hunk_blocks};
use crate::diff_view::{
    HunkDecorations, HunkRef, LineDecoration, LineRef, LineSelection, PatchDirection, PatchError,
    build_patch, hunk_patch,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffLayout {
    #[default]
    Unified,
    SideBySide,
}

impl DiffLayout {
    pub fn for_split(split: bool) -> DiffLayout {
        if split {
            DiffLayout::SideBySide
        } else {
            DiffLayout::Unified
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffRow {
    FileHeader {
        file: usize,
    },
    HunkHeader(HunkRef),
    LineEndings {
        hunk: HunkRef,
        change: LineEndingChange,
    },
    Line(LineRef),
    SplitLine {
        file: usize,
        left: Option<LineRef>,
        right: Option<LineRef>,
    },
    Binary {
        file: usize,
    },
    Truncated {
        file: usize,
    },
}

impl DiffRow {
    pub fn file(&self) -> usize {
        match self {
            DiffRow::FileHeader { file }
            | DiffRow::SplitLine { file, .. }
            | DiffRow::Binary { file }
            | DiffRow::Truncated { file } => *file,
            DiffRow::HunkHeader(hunk) | DiffRow::LineEndings { hunk, .. } => hunk.file,
            DiffRow::Line(line) => line.file,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub path: String,
    pub old_path: Option<String>,
    pub status: ChangeKind,
    pub additions: usize,
    pub deletions: usize,
    pub is_binary: bool,
    pub truncated: bool,
    pub collapsed: bool,
    pub row_offset: usize,
}

#[derive(Debug, Clone)]
pub struct DiffModel {
    diff: Arc<Diff>,
    layout: DiffLayout,
    files: Vec<FileEntry>,
    rows: Vec<DiffRow>,
    decorations: Vec<Vec<Option<HunkDecorations>>>,
}

impl DiffModel {
    pub fn new(diff: impl Into<Arc<Diff>>, layout: DiffLayout) -> DiffModel {
        let diff = diff.into();
        let files = diff
            .files
            .iter()
            .map(|file| FileEntry {
                path: file.path().to_owned(),
                old_path: file.old_path.clone(),
                status: file.status,
                additions: file.additions,
                deletions: file.deletions,
                is_binary: file.is_binary,
                truncated: file.truncated,
                collapsed: false,
                row_offset: 0,
            })
            .collect();
        let decorations = diff
            .files
            .iter()
            .map(|file| vec![None; file.hunks.len()])
            .collect();
        let mut model = DiffModel {
            diff,
            layout,
            files,
            rows: Vec::new(),
            decorations,
        };
        model.rebuild();
        model
    }

    pub fn diff(&self) -> &Arc<Diff> {
        &self.diff
    }

    pub fn layout(&self) -> DiffLayout {
        self.layout
    }

    pub fn set_layout(&mut self, layout: DiffLayout) {
        if self.layout != layout {
            self.layout = layout;
            self.rebuild();
        }
    }

    pub fn rows(&self) -> &[DiffRow] {
        &self.rows
    }

    pub fn row(&self, index: usize) -> Option<DiffRow> {
        self.rows.get(index).copied()
    }

    pub fn files(&self) -> &[FileEntry] {
        &self.files
    }

    pub fn file_diff(&self, file: usize) -> Option<&FileDiff> {
        self.diff.files.get(file)
    }

    pub fn hunk(&self, hunk: HunkRef) -> Option<&Hunk> {
        self.file_diff(hunk.file)?.hunks.get(hunk.hunk)
    }

    pub fn line(&self, line: LineRef) -> Option<&DiffLine> {
        self.hunk(line.hunk_ref())?.lines.get(line.line)
    }

    pub fn decoration(&self, line: LineRef) -> Option<&LineDecoration> {
        self.decorations
            .get(line.file)?
            .get(line.hunk)?
            .as_ref()?
            .lines
            .get(line.line)
    }

    pub fn file_at_row(&self, row: usize) -> Option<usize> {
        self.row(row).map(|row| row.file())
    }

    pub fn set_collapsed(&mut self, file: usize, collapsed: bool) {
        if let Some(entry) = self.files.get_mut(file)
            && entry.collapsed != collapsed
        {
            entry.collapsed = collapsed;
            self.rebuild();
        }
    }

    pub fn toggle_collapsed(&mut self, file: usize) {
        if let Some(entry) = self.files.get(file) {
            self.set_collapsed(file, !entry.collapsed);
        }
    }

    pub fn set_all_collapsed(&mut self, collapsed: bool) {
        for entry in &mut self.files {
            entry.collapsed = collapsed;
        }
        self.rebuild();
    }

    pub fn collapsed_paths(&self) -> Vec<String> {
        self.files
            .iter()
            .filter(|entry| entry.collapsed)
            .map(|entry| entry.path.clone())
            .collect()
    }

    pub fn restore_collapsed<S: AsRef<str>>(&mut self, paths: &[S]) {
        let paths: HashSet<&str> = paths.iter().map(AsRef::as_ref).collect();
        for entry in &mut self.files {
            entry.collapsed = paths.contains(entry.path.as_str());
        }
        self.rebuild();
    }

    pub fn apply_decorations(&mut self, hunk: HunkRef, decorations: HunkDecorations) -> bool {
        let expected = self.hunk(hunk).map(|hunk| hunk.lines.len());
        let Some(slot) = self
            .decorations
            .get_mut(hunk.file)
            .and_then(|hunks| hunks.get_mut(hunk.hunk))
        else {
            return false;
        };
        if expected != Some(decorations.lines.len()) {
            return false;
        }
        *slot = Some(decorations);
        true
    }

    pub fn apply_file_decorations(&mut self, file: usize, decorations: Vec<HunkDecorations>) {
        for (hunk, decorations) in decorations.into_iter().enumerate() {
            self.apply_decorations(HunkRef { file, hunk }, decorations);
        }
    }

    pub fn is_decorated(&self, hunk: HunkRef) -> bool {
        self.decorations
            .get(hunk.file)
            .and_then(|hunks| hunks.get(hunk.hunk))
            .is_some_and(Option::is_some)
    }

    pub fn undecorated_hunks(&self, rows: Range<usize>) -> Vec<HunkRef> {
        let mut hunks: Vec<HunkRef> = Vec::new();
        for row in self.rows_in(rows) {
            let hunk = match row {
                DiffRow::HunkHeader(hunk) => *hunk,
                DiffRow::Line(line) => line.hunk_ref(),
                DiffRow::SplitLine { left, right, .. } => match left.or(*right) {
                    Some(line) => line.hunk_ref(),
                    None => continue,
                },
                _ => continue,
            };
            if !self.is_decorated(hunk) && !hunks.contains(&hunk) {
                hunks.push(hunk);
            }
        }
        hunks
    }

    pub fn undecorated_hunks_everywhere(&self, first: Range<usize>) -> Vec<HunkRef> {
        let mut hunks = self.undecorated_hunks(first);
        let mut queued: HashSet<HunkRef> = hunks.iter().copied().collect();
        for (file, diff) in self.diff.files.iter().enumerate() {
            for hunk in (0..diff.hunks.len()).map(|hunk| HunkRef { file, hunk }) {
                if !self.is_decorated(hunk) && queued.insert(hunk) {
                    hunks.push(hunk);
                }
            }
        }
        hunks
    }

    pub fn next_change(&self, row: usize, forward: bool) -> Option<usize> {
        let starts = |row: &usize| {
            self.is_change(*row)
                && !row
                    .checked_sub(1)
                    .is_some_and(|above| self.is_change(above))
        };
        if forward {
            (row.saturating_add(1)..self.rows.len()).find(starts)
        } else {
            (0..row.min(self.rows.len())).rev().find(starts)
        }
    }

    fn is_change(&self, row: usize) -> bool {
        self.line_refs(row..row + 1).into_iter().any(|line| {
            self.line(line).is_some_and(|line| {
                matches!(line.kind, DiffLineKind::Added | DiffLineKind::Removed)
            })
        })
    }

    pub fn file_rows(&self, file: usize) -> Range<usize> {
        let Some(entry) = self.files.get(file) else {
            return 0..0;
        };
        let end = self
            .files
            .get(file + 1)
            .map_or(self.rows.len(), |next| next.row_offset);
        entry.row_offset..end
    }

    pub fn line_refs(&self, rows: Range<usize>) -> Vec<LineRef> {
        let mut lines = Vec::new();
        for row in self.rows_in(rows) {
            match row {
                DiffRow::Line(line) => lines.push(*line),
                DiffRow::SplitLine { left, right, .. } => {
                    lines.extend(*left);
                    if right != left {
                        lines.extend(*right);
                    }
                }
                _ => {}
            }
        }
        lines
    }

    pub fn selection(&self, rows: Range<usize>) -> Option<LineSelection> {
        LineSelection::from_lines(self.line_refs(rows))
    }

    pub fn selection_patch(
        &self,
        selection: &LineSelection,
        direction: PatchDirection,
    ) -> Result<Vec<u8>, PatchError> {
        let file = self
            .file_diff(selection.file())
            .ok_or(PatchError::NothingSelected)?;
        build_patch(file, selection, direction)
    }

    pub fn hunk_patch(
        &self,
        hunk: HunkRef,
        direction: PatchDirection,
    ) -> Result<Vec<u8>, PatchError> {
        let file = self
            .file_diff(hunk.file)
            .ok_or(PatchError::NothingSelected)?;
        hunk_patch(file, hunk, direction)
    }

    fn rows_in(&self, rows: Range<usize>) -> &[DiffRow] {
        let end = rows.end.min(self.rows.len());
        &self.rows[rows.start.min(end)..end]
    }

    fn rebuild(&mut self) {
        self.rows.clear();
        for (index, file) in self.diff.files.iter().enumerate() {
            let entry = &mut self.files[index];
            entry.row_offset = self.rows.len();
            self.rows.push(DiffRow::FileHeader { file: index });
            if entry.collapsed {
                continue;
            }
            if file.is_binary {
                self.rows.push(DiffRow::Binary { file: index });
                continue;
            }
            if file.truncated {
                self.rows.push(DiffRow::Truncated { file: index });
                continue;
            }
            for (hunk_index, hunk) in file.hunks.iter().enumerate() {
                let hunk_ref = HunkRef {
                    file: index,
                    hunk: hunk_index,
                };
                self.rows.push(DiffRow::HunkHeader(hunk_ref));
                if let Some(change) = line_ending_change(hunk) {
                    self.rows.push(DiffRow::LineEndings {
                        hunk: hunk_ref,
                        change,
                    });
                }
                match self.layout {
                    DiffLayout::Unified => push_unified(&mut self.rows, hunk_ref, hunk),
                    DiffLayout::SideBySide => push_split(&mut self.rows, hunk_ref, hunk),
                }
            }
        }
    }
}

fn line_ref(hunk: HunkRef, line: usize) -> LineRef {
    LineRef {
        file: hunk.file,
        hunk: hunk.hunk,
        line,
    }
}

fn push_unified(rows: &mut Vec<DiffRow>, hunk_ref: HunkRef, hunk: &Hunk) {
    rows.extend((0..hunk.lines.len()).map(|line| DiffRow::Line(line_ref(hunk_ref, line))));
}

fn push_split(rows: &mut Vec<DiffRow>, hunk_ref: HunkRef, hunk: &Hunk) {
    for block in hunk_blocks(hunk) {
        match block {
            HunkBlock::Context(line) => {
                let line = Some(line_ref(hunk_ref, line));
                rows.push(DiffRow::SplitLine {
                    file: hunk_ref.file,
                    left: line,
                    right: line,
                });
            }
            HunkBlock::Change { removed, added } => {
                rows.extend(
                    change_rows(removed, added).map(|(left, right)| DiffRow::SplitLine {
                        file: hunk_ref.file,
                        left: left.map(|line| line_ref(hunk_ref, line)),
                        right: right.map(|line| line_ref(hunk_ref, line)),
                    }),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gitrooter_git::DiffLineKind;

    use super::*;
    use crate::diff_view::fixtures::{file, hunk};
    use crate::diff_view::{Highlighter, decorate_file};

    fn line(file: usize, hunk: usize, line: usize) -> LineRef {
        LineRef { file, hunk, line }
    }

    fn hunk_ref(file: usize, hunk: usize) -> HunkRef {
        HunkRef { file, hunk }
    }

    fn sample() -> Diff {
        let mut binary = file("logo.png", ChangeKind::Modified, Vec::new());
        binary.is_binary = true;
        let mut big = file("big.txt", ChangeKind::Modified, Vec::new());
        big.truncated = true;
        big.additions = 30_000;
        Diff {
            files: vec![
                file(
                    "src/a.rs",
                    ChangeKind::Modified,
                    vec![
                        hunk(1, 1, &[" one", "-two", "+TWO", "+extra", " three"]),
                        hunk(10, 11, &["-gone"]),
                    ],
                ),
                binary,
                big,
                file("new.txt", ChangeKind::Added, vec![hunk(0, 1, &["+x"])]),
            ],
        }
    }

    #[test]
    fn finds_the_start_of_the_next_and_the_previous_change() {
        for (layout, starts) in [
            (DiffLayout::Unified, [3, 8]),
            (DiffLayout::SideBySide, [3, 7]),
        ] {
            let model = DiffModel::new(sample(), layout);
            assert_eq!(model.next_change(0, true), Some(starts[0]));
            assert_eq!(model.next_change(starts[0], true), Some(starts[1]));
            assert_eq!(model.next_change(starts[1], false), Some(starts[0]));
            assert_eq!(model.next_change(starts[0], false), None);
            assert_eq!(model.next_change(model.rows().len(), true), None);
        }
    }

    #[test]
    fn hunks_with_new_line_endings_say_so_below_their_header() {
        let diff = Diff {
            files: vec![file(
                "a.txt",
                ChangeKind::Modified,
                vec![hunk(1, 1, &["-a", "+a\r"]), hunk(9, 9, &["-b", "+c"])],
            )],
        };
        for layout in [DiffLayout::Unified, DiffLayout::SideBySide] {
            let model = DiffModel::new(diff.clone(), layout);
            let notices: Vec<usize> = (0..model.rows().len())
                .filter(|row| matches!(model.row(*row), Some(DiffRow::LineEndings { .. })))
                .collect();
            assert_eq!(notices, [2]);
            assert_eq!(model.row(1), Some(DiffRow::HunkHeader(hunk_ref(0, 0))));
        }
    }

    #[test]
    fn builds_unified_rows_and_file_index() {
        let model = DiffModel::new(sample(), DiffLayout::Unified);
        assert_eq!(
            model.rows(),
            &[
                DiffRow::FileHeader { file: 0 },
                DiffRow::HunkHeader(hunk_ref(0, 0)),
                DiffRow::Line(line(0, 0, 0)),
                DiffRow::Line(line(0, 0, 1)),
                DiffRow::Line(line(0, 0, 2)),
                DiffRow::Line(line(0, 0, 3)),
                DiffRow::Line(line(0, 0, 4)),
                DiffRow::HunkHeader(hunk_ref(0, 1)),
                DiffRow::Line(line(0, 1, 0)),
                DiffRow::FileHeader { file: 1 },
                DiffRow::Binary { file: 1 },
                DiffRow::FileHeader { file: 2 },
                DiffRow::Truncated { file: 2 },
                DiffRow::FileHeader { file: 3 },
                DiffRow::HunkHeader(hunk_ref(3, 0)),
                DiffRow::Line(line(3, 0, 0)),
            ][..]
        );
        let offsets: Vec<usize> = model.files().iter().map(|entry| entry.row_offset).collect();
        assert_eq!(offsets, vec![0, 9, 11, 13]);
        let first = &model.files()[0];
        assert_eq!(
            (first.path.as_str(), first.additions, first.deletions),
            ("src/a.rs", 2, 2)
        );
        assert_eq!(model.files()[2].additions, 30_000);
        assert!(model.files()[2].truncated);
        let added = model.line(line(0, 0, 2)).unwrap();
        assert_eq!(
            (
                added.kind,
                added.old_line,
                added.new_line,
                added.text.as_str()
            ),
            (DiffLineKind::Added, None, Some(2), "TWO")
        );
        assert_eq!(model.file_at_row(10), Some(1));
        assert_eq!(model.file_at_row(99), None);
        assert!(model.line(line(0, 5, 0)).is_none());
    }

    #[test]
    fn builds_side_by_side_rows_with_fillers() {
        let model = DiffModel::new(sample(), DiffLayout::SideBySide);
        let split = |left: Option<LineRef>, right: Option<LineRef>| DiffRow::SplitLine {
            file: 0,
            left,
            right,
        };
        assert_eq!(
            &model.rows()[..9],
            &[
                DiffRow::FileHeader { file: 0 },
                DiffRow::HunkHeader(hunk_ref(0, 0)),
                split(Some(line(0, 0, 0)), Some(line(0, 0, 0))),
                split(Some(line(0, 0, 1)), Some(line(0, 0, 2))),
                split(None, Some(line(0, 0, 3))),
                split(Some(line(0, 0, 4)), Some(line(0, 0, 4))),
                DiffRow::HunkHeader(hunk_ref(0, 1)),
                split(Some(line(0, 1, 0)), None),
                DiffRow::FileHeader { file: 1 },
            ][..]
        );
        assert_eq!(model.files()[3].row_offset, 12);
    }

    #[test]
    fn switches_layout_and_keeps_collapsed_files() {
        let mut model = DiffModel::new(sample(), DiffLayout::Unified);
        model.set_collapsed(0, true);
        model.set_layout(DiffLayout::SideBySide);
        assert_eq!(model.layout(), DiffLayout::SideBySide);
        assert_eq!(model.rows()[0], DiffRow::FileHeader { file: 0 });
        assert_eq!(model.rows()[1], DiffRow::FileHeader { file: 1 });
        assert_eq!(model.files()[3].row_offset, 5);
    }

    #[test]
    fn collapses_and_expands_files() {
        let mut model = DiffModel::new(sample(), DiffLayout::Unified);
        model.toggle_collapsed(0);
        assert!(model.files()[0].collapsed);
        assert_eq!(model.rows().len(), 8);
        assert_eq!(model.files()[1].row_offset, 1);
        model.toggle_collapsed(0);
        assert_eq!(model.rows().len(), 16);
        model.set_all_collapsed(true);
        assert_eq!(model.rows().len(), 4);
        assert_eq!(model.collapsed_paths().len(), 4);
        model.set_all_collapsed(false);
        model.set_collapsed(7, true);
        assert_eq!(model.rows().len(), 16);
    }

    #[test]
    fn restores_collapsed_files_by_path() {
        let mut model = DiffModel::new(sample(), DiffLayout::Unified);
        model.set_collapsed(0, true);
        model.set_collapsed(3, true);
        let paths = model.collapsed_paths();
        assert_eq!(paths, vec!["src/a.rs".to_owned(), "new.txt".to_owned()]);
        let mut refreshed = DiffModel::new(sample(), DiffLayout::Unified);
        refreshed.restore_collapsed(&paths);
        assert_eq!(refreshed.rows(), model.rows());
    }

    #[test]
    fn works_without_decorations_and_applies_them_later() {
        let mut model = DiffModel::new(sample(), DiffLayout::Unified);
        assert!(model.decoration(line(0, 0, 1)).is_none());
        assert_eq!(
            model.undecorated_hunks(0..model.rows().len()),
            vec![hunk_ref(0, 0), hunk_ref(0, 1), hunk_ref(3, 0)]
        );
        assert_eq!(
            model.undecorated_hunks(8..100),
            vec![hunk_ref(0, 1), hunk_ref(3, 0)]
        );
        let highlighter = Highlighter::new();
        let decorations = decorate_file(&highlighter, model.file_diff(0).unwrap());
        assert!(!model.apply_decorations(hunk_ref(0, 1), decorations[0].clone()));
        assert!(!model.apply_decorations(hunk_ref(9, 0), decorations[0].clone()));
        model.apply_file_decorations(0, decorations);
        assert!(model.is_decorated(hunk_ref(0, 1)));
        assert_eq!(model.undecorated_hunks(0..100), vec![hunk_ref(3, 0)]);
        let decoration = model.decoration(line(0, 0, 1)).unwrap();
        assert_eq!(decoration.changes, vec![0..3]);
    }

    #[test]
    fn lists_hunks_of_collapsed_files_after_the_visible_ones() {
        let mut model = DiffModel::new(sample(), DiffLayout::Unified);
        model.set_collapsed(0, true);
        assert_eq!(model.undecorated_hunks(0..100), vec![hunk_ref(3, 0)]);
        assert_eq!(
            model.undecorated_hunks_everywhere(0..100),
            vec![hunk_ref(3, 0), hunk_ref(0, 0), hunk_ref(0, 1)]
        );
        assert_eq!(model.file_rows(0), 0..1);
        assert_eq!(model.file_rows(3), 5..8);
        assert_eq!(model.file_rows(9), 0..0);
    }

    #[test]
    fn collects_line_selections_from_rows() {
        let model = DiffModel::new(sample(), DiffLayout::Unified);
        let selection = model.selection(3..5).unwrap();
        assert_eq!(selection.file(), 0);
        assert_eq!(
            selection.lines().collect::<Vec<_>>(),
            vec![line(0, 0, 1), line(0, 0, 2)]
        );
        let patch = model
            .selection_patch(&selection, PatchDirection::Forward)
            .unwrap();
        assert!(
            String::from_utf8(patch)
                .unwrap()
                .contains("@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n")
        );
        assert!(model.selection(9..13).is_none());
        let crossing = model.selection(8..16).unwrap();
        assert_eq!(crossing.lines().collect::<Vec<_>>(), vec![line(0, 1, 0)]);
    }

    #[test]
    fn collects_both_sides_of_split_rows() {
        let model = DiffModel::new(sample(), DiffLayout::SideBySide);
        assert_eq!(
            model.line_refs(2..5),
            vec![line(0, 0, 0), line(0, 0, 1), line(0, 0, 2), line(0, 0, 3)]
        );
    }

    #[test]
    fn builds_hunk_patches() {
        let model = DiffModel::new(sample(), DiffLayout::Unified);
        let patch = model
            .hunk_patch(hunk_ref(0, 1), PatchDirection::Forward)
            .unwrap();
        assert!(patch.ends_with(b"@@ -10,1 +9,0 @@\n-gone\n"));
        assert!(
            model
                .hunk_patch(hunk_ref(1, 0), PatchDirection::Forward)
                .is_err()
        );
    }
}
