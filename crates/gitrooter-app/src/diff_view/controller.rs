use std::cell::Cell;
use std::ops::Range;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use gitrooter_git::Diff;
use slint::{Model, ModelRc, Timer, TimerMode, VecModel};

use crate::diff_view::decoration_worker::DecorationWorker;
use crate::diff_view::slint_model::{DiffRows, gutter_digits, max_columns, view_file};
use crate::diff_view::{
    DiffLayout, DiffModel, DiffRow, HunkRef, LineRef, LineSelection, PatchDirection, PatchError,
};
use crate::{DiffViewFile, DiffViewRow, DiffViewSide};

const POLL_INTERVAL: Duration = Duration::from_millis(16);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffSummary {
    pub files: usize,
    pub additions: usize,
    pub deletions: usize,
    pub max_columns: usize,
    pub gutter_digits: usize,
}

pub struct DiffViewController {
    rows: Rc<DiffRows>,
    files: Rc<VecModel<DiffViewFile>>,
    worker: DecorationWorker,
    timer: Timer,
    generation: Cell<u64>,
    layout: Cell<DiffLayout>,
    anchor: Cell<Option<(usize, DiffViewSide)>>,
    summary: Cell<DiffSummary>,
    this: Weak<DiffViewController>,
}

impl DiffViewController {
    pub fn new() -> Rc<DiffViewController> {
        Rc::new_cyclic(|this| DiffViewController {
            rows: Rc::new(DiffRows::default()),
            files: Rc::new(VecModel::default()),
            worker: DecorationWorker::new(),
            timer: Timer::default(),
            generation: Cell::new(0),
            layout: Cell::new(DiffLayout::Unified),
            anchor: Cell::new(None),
            summary: Cell::new(DiffSummary::default()),
            this: this.clone(),
        })
    }

    pub fn rows(&self) -> ModelRc<DiffViewRow> {
        ModelRc::from(Rc::clone(&self.rows) as Rc<dyn Model<Data = DiffViewRow>>)
    }

    pub fn files(&self) -> ModelRc<DiffViewFile> {
        ModelRc::from(Rc::clone(&self.files) as Rc<dyn Model<Data = DiffViewFile>>)
    }

    pub fn summary(&self) -> DiffSummary {
        self.summary.get()
    }

    pub fn layout(&self) -> DiffLayout {
        self.layout.get()
    }

    pub fn set_diff(&self, diff: impl Into<Arc<Diff>>) {
        let diff = diff.into();
        let collapsed = self
            .rows
            .model()
            .as_ref()
            .map(DiffModel::collapsed_paths)
            .unwrap_or_default();
        let mut model = DiffModel::new(Arc::clone(&diff), self.layout.get());
        if !collapsed.is_empty() {
            model.restore_collapsed(&collapsed);
        }
        let hunks = model.undecorated_hunks_everywhere(0..model.rows().len());
        self.summary.set(DiffSummary {
            files: diff.files.len(),
            additions: diff.files.iter().map(|file| file.additions).sum(),
            deletions: diff.files.iter().map(|file| file.deletions).sum(),
            max_columns: max_columns(&diff),
            gutter_digits: gutter_digits(&diff),
        });
        self.anchor.set(None);
        self.rows.replace(Some(model));
        self.refresh_files();
        self.generation.set(self.generation.get() + 1);
        self.worker.submit(self.generation.get(), diff, hunks);
        self.start_polling();
    }

    pub fn clear(&self) {
        self.worker.cancel();
        self.generation.set(self.generation.get() + 1);
        self.anchor.set(None);
        self.summary.set(DiffSummary::default());
        self.rows.replace(None);
        self.refresh_files();
    }

    pub fn set_layout(&self, layout: DiffLayout) {
        if self.layout.replace(layout) != layout {
            self.anchor.set(None);
            self.rows.update(|model| model.set_layout(layout));
            self.refresh_files();
        }
    }

    pub fn toggle_file(&self, file: usize) {
        self.anchor.set(None);
        self.rows.update(|model| model.toggle_collapsed(file));
        self.drop_hidden_selection();
        self.refresh_files();
        let rows = self
            .rows
            .model()
            .as_ref()
            .map(|model| model.file_rows(file));
        if let Some(rows) = rows {
            self.show_rows(rows);
        }
    }

    pub fn set_all_collapsed(&self, collapsed: bool) {
        self.anchor.set(None);
        self.rows.update(|model| model.set_all_collapsed(collapsed));
        self.drop_hidden_selection();
        self.refresh_files();
    }

    pub fn file_path(&self, file: usize) -> Option<String> {
        let model = self.rows.model();
        Some(model.as_ref()?.files().get(file)?.path.clone())
    }

    pub fn show_rows(&self, rows: Range<usize>) {
        let hunks = match self.rows.model().as_ref() {
            Some(model) => model.undecorated_hunks(rows),
            None => return,
        };
        if !hunks.is_empty() {
            self.worker.prioritize(&hunks);
            if !self.timer.running() {
                self.start_polling();
            }
        }
    }

    pub fn press(&self, row: usize, side: DiffViewSide, extend: bool) {
        let anchor = match self.anchor.get() {
            Some((anchor, anchor_side)) if extend && anchor_side == side => anchor,
            _ => row,
        };
        self.anchor.set(Some((anchor, side)));
        self.select_rows(anchor, row, side);
    }

    pub fn step(&self, row: usize, delta: isize, extend: bool) -> Option<usize> {
        let next = {
            let model = self.rows.model();
            let model = model.as_ref()?;
            let anchor = self.anchor.get().filter(|_| extend);
            let mut next = row.checked_add_signed(delta)?;
            loop {
                let found = model.row(next)?;
                if anchor.is_some_and(|(anchor, _)| model.file_at_row(anchor) != Some(found.file()))
                {
                    return None;
                }
                if !side_lines(found, DiffViewSide::Both).is_empty() {
                    break next;
                }
                next = next.checked_add_signed(if delta < 0 { -1 } else { 1 })?;
            }
        };
        self.press(next, DiffViewSide::Both, extend);
        Some(next)
    }

    pub fn next_change(&self, row: usize, forward: bool) -> Option<usize> {
        self.rows.model().as_ref()?.next_change(row, forward)
    }

    pub fn drag(&self, row: usize, side: DiffViewSide) {
        if let Some((anchor, anchor_side)) = self.anchor.get()
            && anchor_side == side
        {
            self.select_rows(anchor, row, side);
        }
    }

    pub fn clear_selection(&self) {
        self.anchor.set(None);
        self.rows.set_selection(None);
    }

    pub fn selection(&self) -> Option<LineSelection> {
        self.rows.selection().clone()
    }

    pub fn selected_line_count(&self) -> usize {
        self.rows.selection().as_ref().map_or(0, LineSelection::len)
    }

    pub fn selected_text(&self) -> String {
        let model = self.rows.model();
        let selection = self.rows.selection();
        let (Some(model), Some(selection)) = (model.as_ref(), selection.as_ref()) else {
            return String::new();
        };
        selection
            .lines()
            .filter_map(|line| model.line(line))
            .filter(|line| line.kind != gitrooter_git::DiffLineKind::NoNewline)
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn selection_patch(&self, direction: PatchDirection) -> Result<Vec<u8>, PatchError> {
        let model = self.rows.model();
        let selection = self.rows.selection();
        match (model.as_ref(), selection.as_ref()) {
            (Some(model), Some(selection)) => model.selection_patch(selection, direction),
            _ => Err(PatchError::NothingSelected),
        }
    }

    pub fn hunk_patch(
        &self,
        hunk: HunkRef,
        direction: PatchDirection,
    ) -> Result<Vec<u8>, PatchError> {
        self.rows
            .model()
            .as_ref()
            .ok_or(PatchError::NothingSelected)?
            .hunk_patch(hunk, direction)
    }

    pub fn is_decorating(&self) -> bool {
        !self.worker.is_idle()
    }

    pub fn apply_decorations(&self) -> usize {
        let generation = self.generation.get();
        let mut applied = 0;
        for decorated in self.worker.take_results() {
            if decorated.generation == generation {
                self.rows.decorate(decorated.hunk, decorated.decorations);
                applied += 1;
            }
        }
        applied
    }

    fn poll(&self) {
        let idle = self.worker.is_idle();
        self.apply_decorations();
        if idle {
            self.timer.stop();
        }
    }

    fn start_polling(&self) {
        let this = self.this.clone();
        self.timer
            .start(TimerMode::Repeated, POLL_INTERVAL, move || {
                if let Some(controller) = this.upgrade() {
                    controller.poll();
                }
            });
    }

    fn drop_hidden_selection(&self) {
        let hidden = {
            let model = self.rows.model();
            let selection = self.rows.selection();
            match (model.as_ref(), selection.as_ref()) {
                (Some(model), Some(selection)) => model
                    .files()
                    .get(selection.file())
                    .is_none_or(|entry| entry.collapsed),
                _ => false,
            }
        };
        if hidden {
            self.rows.set_selection(None);
        }
    }

    fn refresh_files(&self) {
        let files: Vec<DiffViewFile> = self
            .rows
            .model()
            .as_ref()
            .map(|model| model.files().iter().map(view_file).collect())
            .unwrap_or_default();
        self.files.set_vec(files);
    }

    fn select_rows(&self, anchor: usize, row: usize, side: DiffViewSide) {
        let selection = {
            let model = self.rows.model();
            let Some(model) = model.as_ref() else {
                return;
            };
            let rows = anchor.min(row)..anchor.max(row) + 1;
            let anchor_file = model.file_at_row(anchor);
            let lines = model.rows()
                [rows.start.min(model.rows().len())..rows.end.min(model.rows().len())]
                .iter()
                .filter(|row| Some(row.file()) == anchor_file)
                .flat_map(|row| side_lines(*row, side));
            LineSelection::from_lines(lines)
        };
        self.rows.set_selection(selection);
    }
}

fn side_lines(row: DiffRow, side: DiffViewSide) -> Vec<LineRef> {
    match (row, side) {
        (DiffRow::Line(line), _) => vec![line],
        (DiffRow::SplitLine { left, .. }, DiffViewSide::Left) => left.into_iter().collect(),
        (DiffRow::SplitLine { right, .. }, DiffViewSide::Right) => right.into_iter().collect(),
        (DiffRow::SplitLine { left, right, .. }, DiffViewSide::Both) => left
            .into_iter()
            .chain(right.filter(|line| Some(*line) != left))
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use gitrooter_git::ChangeKind;

    use super::*;
    use crate::diff_view::fixtures::{file, hunk};
    use crate::{DiffViewLineKind, DiffViewToken};

    fn sample() -> Diff {
        Diff {
            files: vec![
                file(
                    "src/a.rs",
                    ChangeKind::Modified,
                    vec![hunk(
                        1,
                        1,
                        &[" let a = 1;", "-let b = 2;", "+let b = 3;", "+let c = 4;"],
                    )],
                ),
                file(
                    "src/b.py",
                    ChangeKind::Added,
                    vec![hunk(0, 1, &["+x = 1", "+y = 2"])],
                ),
            ],
        }
    }

    fn wait_for_decorations(controller: &DiffViewController) {
        let started = Instant::now();
        while controller.is_decorating() || controller.apply_decorations() > 0 {
            assert!(started.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
        }
        controller.apply_decorations();
    }

    #[test]
    fn loads_a_diff_and_summarises_it() {
        let controller = DiffViewController::new();
        assert_eq!(controller.rows().row_count(), 0);
        controller.set_diff(sample());
        assert_eq!(controller.rows().row_count(), 10);
        assert_eq!(controller.files().row_count(), 2);
        assert_eq!(
            controller.summary(),
            DiffSummary {
                files: 2,
                additions: 4,
                deletions: 1,
                max_columns: 10,
                gutter_digits: 3,
            }
        );
        controller.clear();
        assert_eq!(controller.rows().row_count(), 0);
        assert_eq!(controller.files().row_count(), 0);
        assert_eq!(controller.summary(), DiffSummary::default());
    }

    #[test]
    fn shows_plain_text_first_and_colours_later() {
        let controller = DiffViewController::new();
        controller.set_diff(sample());
        let rows = controller.rows();
        assert_eq!(rows.row_data(3).unwrap().left.text.as_str(), "let b = 2;");
        controller.show_rows(0..rows.row_count());
        wait_for_decorations(&controller);
        let removed = rows.row_data(3).unwrap().left;
        assert_eq!(removed.kind, DiffViewLineKind::Removed);
        assert_eq!(
            removed.segments.row_data(0).unwrap().token,
            DiffViewToken::Keyword
        );
        assert!(rows.row_data(8).unwrap().left.segments.row_count() > 0);
    }

    #[test]
    fn ignores_decorations_of_a_replaced_diff() {
        let controller = DiffViewController::new();
        controller.set_diff(sample());
        controller.set_diff(Diff {
            files: vec![file("c.txt", ChangeKind::Added, vec![hunk(0, 1, &["+z"])])],
        });
        wait_for_decorations(&controller);
        assert_eq!(controller.rows().row_count(), 3);
        assert_eq!(
            controller.rows().row_data(2).unwrap().left.text.as_str(),
            "z"
        );
    }

    #[test]
    fn selects_lines_by_click_shift_click_and_drag() {
        let controller = DiffViewController::new();
        controller.set_diff(sample());
        controller.press(3, DiffViewSide::Both, false);
        assert_eq!(controller.selected_line_count(), 1);
        assert_eq!(controller.selected_text(), "let b = 2;");
        controller.press(5, DiffViewSide::Both, true);
        assert_eq!(controller.selected_line_count(), 3);
        assert_eq!(
            controller.selected_text(),
            "let b = 2;\nlet b = 3;\nlet c = 4;"
        );
        assert!(controller.rows().row_data(4).unwrap().left.selected);
        controller.press(4, DiffViewSide::Both, false);
        controller.drag(2, DiffViewSide::Both);
        assert_eq!(
            controller.selected_text(),
            "let a = 1;\nlet b = 2;\nlet b = 3;"
        );
        assert!(!controller.rows().row_data(5).unwrap().left.selected);
        controller.drag(8, DiffViewSide::Both);
        assert_eq!(controller.selection().unwrap().file(), 0);
        assert_eq!(controller.selected_line_count(), 2);
        let patch = String::from_utf8(controller.selection_patch(PatchDirection::Forward).unwrap())
            .unwrap();
        assert!(patch.contains("+let b = 3;\n+let c = 4;\n"));
        controller.clear_selection();
        assert_eq!(controller.selected_line_count(), 0);
        assert_eq!(controller.selected_text(), "");
        assert!(!controller.rows().row_data(4).unwrap().left.selected);
    }

    #[test]
    fn steps_from_line_to_line() {
        let controller = DiffViewController::new();
        assert_eq!(controller.step(0, 0, false), None);
        controller.set_diff(sample());
        assert_eq!(controller.step(0, 0, false), Some(2));
        assert_eq!(controller.selected_text(), "let a = 1;");
        assert_eq!(controller.step(2, -1, false), None);
        assert_eq!(controller.step(2, 1, false), Some(3));
        assert_eq!(controller.step(3, 1, true), Some(4));
        assert_eq!(controller.selected_text(), "let b = 2;\nlet b = 3;");
        assert_eq!(controller.step(4, 1, true), Some(5));
        assert_eq!(controller.step(5, 1, true), None);
        assert_eq!(controller.selected_line_count(), 3);
        assert_eq!(controller.step(5, 1, false), Some(8));
        assert_eq!(controller.selected_text(), "x = 1");
        assert_eq!(controller.step(8, -1, false), Some(5));
        assert_eq!(controller.step(9, 1, false), None);
    }

    #[test]
    fn selects_one_side_in_split_layout() {
        let controller = DiffViewController::new();
        controller.set_layout(DiffLayout::SideBySide);
        controller.set_diff(sample());
        controller.press(3, DiffViewSide::Right, false);
        controller.drag(4, DiffViewSide::Right);
        assert_eq!(controller.selected_text(), "let b = 3;\nlet c = 4;");
        controller.drag(4, DiffViewSide::Left);
        assert_eq!(controller.selected_line_count(), 2);
        controller.press(3, DiffViewSide::Left, true);
        assert_eq!(controller.selected_text(), "let b = 2;");
        let row = controller.rows().row_data(3).unwrap();
        assert!(row.left.selected);
        assert!(!row.right.selected);
    }

    #[test]
    fn collapses_files_and_updates_the_file_list() {
        let controller = DiffViewController::new();
        controller.set_diff(sample());
        assert_eq!(controller.files().row_data(1).unwrap().row, 6);
        controller.toggle_file(0);
        assert_eq!(controller.rows().row_count(), 5);
        let files = controller.files();
        assert!(files.row_data(0).unwrap().collapsed);
        assert_eq!(files.row_data(1).unwrap().row, 1);
        controller.set_diff(sample());
        assert!(controller.files().row_data(0).unwrap().collapsed);
        controller.set_all_collapsed(false);
        assert_eq!(controller.rows().row_count(), 10);
        controller.set_all_collapsed(true);
        assert_eq!(controller.rows().row_count(), 2);
        assert_eq!(controller.file_path(1).as_deref(), Some("src/b.py"));
        assert!(controller.file_path(5).is_none());
    }

    #[test]
    fn expanding_a_file_collapsed_before_a_reload_gets_colours() {
        let controller = DiffViewController::new();
        controller.set_diff(sample());
        controller.set_all_collapsed(true);
        controller.set_diff(sample());
        wait_for_decorations(&controller);
        controller.toggle_file(0);
        let rows = controller.rows();
        controller.show_rows(0..rows.row_count());
        wait_for_decorations(&controller);
        assert!(rows.row_data(3).unwrap().left.segments.row_count() > 0);
        controller.toggle_file(1);
        wait_for_decorations(&controller);
        assert!(rows.row_data(8).unwrap().left.segments.row_count() > 0);
    }

    #[test]
    fn a_minified_line_stays_cheap_to_show() {
        let mut line = String::from("+");
        while line.len() < 1_000_000 {
            line.push_str("var a=function(b,c){return b+c*2};");
        }
        let total = line.chars().count() - 1;
        let controller = DiffViewController::new();
        let started = Instant::now();
        controller.set_diff(Diff {
            files: vec![file(
                "dist/app.min.js",
                ChangeKind::Added,
                vec![hunk(0, 1, &[line.as_str(), "+let x = 1;"])],
            )],
        });
        let rows = controller.rows();
        controller.show_rows(0..rows.row_count());
        wait_for_decorations(&controller);
        assert!(started.elapsed() < Duration::from_secs(5));
        for index in 0..rows.row_count() {
            let started = Instant::now();
            rows.row_data(index).unwrap();
            assert!(
                started.elapsed() < Duration::from_millis(200),
                "row {index}"
            );
        }
        let cell = rows.row_data(2).unwrap().left;
        assert_eq!(cell.segments.row_count(), 0);
        assert!(
            cell.text
                .ends_with(&format!("line truncated ({total} chars)"))
        );
        assert!(cell.text.chars().count() < 2_100);
        assert!(controller.summary().max_columns < 2_100);
        assert!(rows.row_data(3).unwrap().left.segments.row_count() > 0);
    }

    #[test]
    fn collapsing_a_file_clears_its_selection() {
        let controller = DiffViewController::new();
        controller.set_diff(sample());
        controller.press(3, DiffViewSide::Both, false);
        controller.toggle_file(1);
        assert_eq!(controller.selected_line_count(), 1);
        controller.toggle_file(1);
        controller.toggle_file(0);
        assert_eq!(controller.selected_line_count(), 0);
        controller.toggle_file(0);
        controller.press(3, DiffViewSide::Both, false);
        controller.set_all_collapsed(true);
        assert_eq!(controller.selected_line_count(), 0);
    }

    #[test]
    fn switches_layout_and_builds_hunk_patches() {
        let controller = DiffViewController::new();
        controller.set_diff(sample());
        controller.set_layout(DiffLayout::SideBySide);
        assert_eq!(controller.layout(), DiffLayout::SideBySide);
        assert_eq!(controller.rows().row_count(), 9);
        let patch = String::from_utf8(
            controller
                .hunk_patch(HunkRef { file: 1, hunk: 0 }, PatchDirection::Forward)
                .unwrap(),
        )
        .unwrap();
        assert!(patch.ends_with("+x = 1\n+y = 2\n"));
    }
}
