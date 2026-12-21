mod commit_message;
mod diff_load;
mod external_tool;
mod file_action;
mod file_list;
mod ignore;
mod patch_action;
mod rows;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use gitrooter_git::{CommitDetails, CommitId, ConflictSide, Diff};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use crate::diff_view::{DiffLayout, DiffViewController, HunkRef, LineSelection};
use crate::windows::WindowController;
use crate::windows::repository::system_open::open_folder;
use crate::windows::repository::{Confirmation, ReloadKind, RepositoryController, RepositoryView};
use crate::{
    ChangesArea, ChangesRow, ChangesViewState, DiffViewAction, DiffViewSide, MenuEntry, Tone,
};

use commit_message::{
    CommitInput, blocked_reason, commit_label, commit_message, counter_text, split_message,
    summary_too_long,
};
use diff_load::DiffLoad;
use external_tool::{diff_tool_args, merge_tool_args, run_tool};
use file_action::{FileAction, MenuItem, menu_items, toggle_action};
use file_list::{
    ChangeArea, ChangeLists, ChangeStatus, FileChange, ListEntry, flat_entries, neighbour,
    replacement, tree_entries,
};
use ignore::{append_pattern, extension_pattern, file_pattern};
use patch_action::{PatchOperation, PreparedPatch, hunk_selection, operations};
use rows::{change_area, sync_model, view_area, view_row, view_status};

const SPLIT: &str = "changes-split";
const WRAP: &str = "changes-wrap";
const UNSTAGED_TREE: &str = "changes-unstaged-tree";
const STAGED_TREE: &str = "changes-staged-tree";
const LIST_SPLITTER: &str = "changes.files";
const AREAS: [ChangeArea; 3] = [
    ChangeArea::Conflicted,
    ChangeArea::Unstaged,
    ChangeArea::Staged,
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Selected {
    area: ChangeArea,
    path: String,
}

struct Shown {
    selected: Selected,
    load: DiffLoad,
    diff: Arc<Diff>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MenuTarget {
    area: ChangeArea,
    key: String,
    folder: bool,
}

struct Amending {
    head: CommitId,
    loaded: Option<(String, String)>,
}

#[derive(Default)]
struct State {
    lists: ChangeLists,
    loaded: bool,
    selected: Option<Selected>,
    trees: HashSet<ChangeArea>,
    collapsed: HashMap<ChangeArea, HashSet<String>>,
    shown: Option<Shown>,
    menu_target: Option<MenuTarget>,
    draft: Option<(String, String)>,
    amending: Option<Amending>,
    committing: bool,
}

pub struct ChangesView {
    controller: Weak<RepositoryController>,
    diff: Rc<DiffViewController>,
    conflicted_rows: Rc<VecModel<ChangesRow>>,
    unstaged_rows: Rc<VecModel<ChangesRow>>,
    staged_rows: Rc<VecModel<ChangesRow>>,
    state: RefCell<State>,
    generation: Cell<u64>,
}

impl ChangesView {
    pub fn new(controller: Weak<RepositoryController>) -> ChangesView {
        ChangesView {
            controller,
            diff: DiffViewController::new(),
            conflicted_rows: Rc::new(VecModel::default()),
            unstaged_rows: Rc::new(VecModel::default()),
            staged_rows: Rc::new(VecModel::default()),
            state: RefCell::new(State::default()),
            generation: Cell::new(0),
        }
    }

    fn rows(&self, area: ChangeArea) -> &Rc<VecModel<ChangesRow>> {
        match area {
            ChangeArea::Conflicted => &self.conflicted_rows,
            ChangeArea::Unstaged => &self.unstaged_rows,
            ChangeArea::Staged => &self.staged_rows,
        }
    }

    fn setup(&self, controller: &Rc<RepositoryController>) {
        let state = global(controller);
        state.set_conflicted_rows(ModelRc::from(Rc::clone(&self.conflicted_rows)));
        state.set_unstaged_rows(ModelRc::from(Rc::clone(&self.unstaged_rows)));
        state.set_staged_rows(ModelRc::from(Rc::clone(&self.staged_rows)));
        state.set_diff_rows(self.diff.rows());
        state.set_diff_files(self.diff.files());
        let settings = controller.settings();
        state.set_diff_context_lines(i32::try_from(settings.default_diff_context).unwrap_or(3));
        state.set_diff_ignore_whitespace(settings.diff_ignore_whitespace);
        if let Some(width) = controller
            .window_state()
            .splitter_positions
            .get(LIST_SPLITTER)
        {
            state.set_list_width(*width);
        }
        self.restore_choices(controller);
        self.show_empty(controller);
        self.refresh_commit(controller);
        self.bind(controller);
    }

    fn restore_choices(&self, controller: &Rc<RepositoryController>) {
        let ui = global(controller);
        let saved = controller.window_state();
        let choice = |key: &str| saved.view_choice(key).unwrap_or_default();
        ui.set_diff_side_by_side(choice(SPLIT));
        self.diff.set_layout(DiffLayout::for_split(choice(SPLIT)));
        ui.set_diff_wrap(choice(WRAP));
        ui.set_unstaged_tree(choice(UNSTAGED_TREE));
        ui.set_staged_tree(choice(STAGED_TREE));
        let trees = &mut self.state.borrow_mut().trees;
        for area in AREAS {
            if tree_choice(area).is_some_and(choice) {
                trees.insert(area);
            }
        }
    }

    fn bind(&self, controller: &Rc<RepositoryController>) {
        let state = global(controller);
        let weak = Rc::downgrade(controller);
        state.on_row_clicked(handler2(
            &weak,
            |view, controller, area: ChangesArea, row: ChangesRow| {
                view.row_clicked(controller, change_area(area), &row);
            },
        ));
        state.on_row_activated(handler2(
            &weak,
            |view, controller, area: ChangesArea, row: ChangesRow| {
                if !row.folder {
                    let area = change_area(area);
                    view.select(controller, area, row.key.to_string());
                    view.file_action(controller, toggle_action(area));
                }
            },
        ));
        state.on_row_context_requested(handler2(
            &weak,
            |view, controller, area: ChangesArea, row: ChangesRow| {
                view.context_requested(controller, change_area(area), &row);
            },
        ));
        let menu = weak.clone();
        state.on_menu_activated(move |id| {
            menu.upgrade()
                .and_then(|controller| controller.changes.menu_activated(&controller, &id))
                .unwrap_or_default()
                .into()
        });
        state.on_conflict_action(handler2(
            &weak,
            |view, controller, row: ChangesRow, id: SharedString| {
                view.select(controller, ChangeArea::Conflicted, row.key.to_string());
                if let Some(action) = FileAction::from_id(&id) {
                    view.file_action(controller, action);
                }
            },
        ));
        state.on_tree_toggled(handler2(
            &weak,
            |view, controller, area: ChangesArea, tree: bool| {
                view.tree_toggled(controller, change_area(area), tree);
            },
        ));
        state.on_stage_all(handler0(&weak, |view, controller| {
            view.stage_all(controller)
        }));
        state.on_unstage_all(handler0(&weak, |_, controller| {
            controller.run_git_action("Unstage all", |action| action.repository().unstage_all());
        }));
        state.on_toggle_selected(handler0(&weak, |view, controller| {
            if let Some(selected) = view.selected() {
                view.file_action(controller, toggle_action(selected.area));
            }
        }));
        state.on_discard_selected(handler0(&weak, |view, controller| {
            if view
                .selected()
                .is_some_and(|selected| selected.area != ChangeArea::Conflicted)
            {
                view.file_action(controller, FileAction::Discard);
            }
        }));
        state.on_move_selection(handler1(&weak, |view, controller, delta: i32| {
            view.move_selection(controller, isize::try_from(delta).unwrap_or_default());
        }));
        state.on_list_resized(handler1(&weak, |_, controller, width: f32| {
            controller.update_window_state(|state| {
                state
                    .splitter_positions
                    .insert(LIST_SPLITTER.to_owned(), width);
            });
        }));
        state.on_file_action(handler1(&weak, |view, controller, id: SharedString| {
            if let Some(action) = FileAction::from_id(&id) {
                view.file_action(controller, action);
            }
        }));
        state.on_line_action(handler1(&weak, |view, controller, id: SharedString| {
            if let Some(operation) = PatchOperation::from_id(&id) {
                view.line_action(controller, operation);
            }
        }));
        state.on_hunk_action(handler3(
            &weak,
            |view, controller, id: SharedString, file: i32, hunk: i32| {
                if let Some(operation) = PatchOperation::from_id(&id) {
                    let hunk = HunkRef {
                        file: index(file),
                        hunk: index(hunk),
                    };
                    view.hunk_action(controller, operation, hunk);
                }
            },
        ));
        state.on_diff_layout_toggled(handler1(&weak, |view, controller, side_by_side: bool| {
            view.diff.set_layout(DiffLayout::for_split(side_by_side));
            controller.save_view_choice(SPLIT, side_by_side);
        }));
        state.on_diff_wrap_toggled(handler1(&weak, |_, controller, wrap: bool| {
            controller.save_view_choice(WRAP, wrap);
        }));
        state.on_diff_gutter_pressed(handler3(
            &weak,
            |view, controller, row: i32, side: DiffViewSide, extend: bool| {
                view.diff.press(index(row), side, extend);
                view.selection_changed(controller);
            },
        ));
        state.on_diff_gutter_dragged(handler2(
            &weak,
            |view, controller, row: i32, side: DiffViewSide| {
                view.diff.drag(index(row), side);
                view.selection_changed(controller);
            },
        ));
        state.on_diff_selection_cleared(handler0(&weak, |view, controller| {
            view.diff.clear_selection();
            view.selection_changed(controller);
        }));
        let copy = weak.clone();
        state.on_diff_copy_selection(move || {
            copy.upgrade()
                .map(|controller| controller.changes.diff.selected_text())
                .unwrap_or_default()
                .into()
        });
        state.on_diff_rows_shown(handler2(&weak, |view, _, first: i32, count: i32| {
            let first = index(first);
            view.diff.show_rows(first..first + index(count));
        }));
        state.on_diff_context_lines_changed(handler1(&weak, |view, controller, _: i32| {
            view.load_diff(controller, true);
        }));
        state.on_diff_ignore_whitespace_changed(handler1(&weak, |view, controller, _: bool| {
            view.load_diff(controller, true);
        }));
        state.on_diff_open_file(handler0(&weak, |view, controller| {
            view.file_action(controller, FileAction::Open);
        }));
        state.on_summary_edited(handler1(&weak, |view, controller, _: SharedString| {
            view.refresh_commit(controller);
        }));
        state.on_amend_toggled(handler1(&weak, |view, controller, amend: bool| {
            view.amend_toggled(controller, amend);
        }));
        state.on_commit(handler1(&weak, |view, controller, push: bool| {
            view.commit(controller, push);
        }));
    }

    fn selected(&self) -> Option<Selected> {
        self.state.borrow().selected.clone()
    }

    fn selected_file(&self) -> Option<(ChangeArea, FileChange)> {
        let state = self.state.borrow();
        let selected = state.selected.as_ref()?;
        let file = state.lists.find(selected.area, &selected.path)?.clone();
        Some((selected.area, file))
    }

    fn status_changed(&self, controller: &Rc<RepositoryController>) {
        let Some(lists) = controller
            .snapshot()
            .status
            .as_ref()
            .map(ChangeLists::from_status)
        else {
            return;
        };
        let keep = {
            let mut state = self.state.borrow_mut();
            let previous = std::mem::replace(&mut state.lists, lists);
            state.loaded = true;
            let selected = state
                .selected
                .clone()
                .and_then(|selected| next_selection(&previous, &state.lists, &selected))
                .or_else(|| first_file(&state.lists));
            let keep = selected.is_some() && selected == state.selected;
            state.selected = selected;
            keep
        };
        self.refresh_lists(controller);
        self.refresh_selection(controller);
        self.stop_outdated_amend(controller);
        self.refresh_commit(controller);
        self.load_diff(controller, keep);
    }

    fn entries(&self, area: ChangeArea) -> Vec<ListEntry> {
        let state = self.state.borrow();
        let files = state.lists.list(area);
        if area != ChangeArea::Conflicted && state.trees.contains(&area) {
            let collapsed = state.collapsed.get(&area).cloned().unwrap_or_default();
            tree_entries(files, &collapsed)
        } else {
            flat_entries(files)
        }
    }

    fn refresh_lists(&self, controller: &Rc<RepositoryController>) {
        for area in AREAS {
            let rows = self.entries(area).iter().map(view_row).collect();
            sync_model(self.rows(area), rows);
        }
        let state = self.state.borrow();
        let ui = global(controller);
        ui.set_loaded(state.loaded);
        ui.set_unstaged_count(count(state.lists.unstaged.len()));
        ui.set_staged_count(count(state.lists.staged.len()));
    }

    fn refresh_selection(&self, controller: &Rc<RepositoryController>) {
        let ui = global(controller);
        match self.selected() {
            Some(selected) => {
                ui.set_selected_area(view_area(selected.area));
                ui.set_selected_key(selected.path.into());
            }
            None => ui.set_selected_key(SharedString::new()),
        }
    }

    fn select(&self, controller: &Rc<RepositoryController>, area: ChangeArea, path: String) {
        let selected = Selected { area, path };
        if self.state.borrow().selected.as_ref() == Some(&selected) {
            return;
        }
        self.state.borrow_mut().selected = Some(selected);
        self.refresh_selection(controller);
        self.load_diff(controller, false);
    }

    fn row_clicked(
        &self,
        controller: &Rc<RepositoryController>,
        area: ChangeArea,
        row: &ChangesRow,
    ) {
        if row.folder {
            {
                let mut state = self.state.borrow_mut();
                let collapsed = state.collapsed.entry(area).or_default();
                if !collapsed.remove(row.key.as_str()) {
                    collapsed.insert(row.key.to_string());
                }
            }
            self.refresh_lists(controller);
        } else {
            self.select(controller, area, row.key.to_string());
        }
    }

    fn tree_toggled(&self, controller: &Rc<RepositoryController>, area: ChangeArea, tree: bool) {
        {
            let mut state = self.state.borrow_mut();
            if tree {
                state.trees.insert(area);
            } else {
                state.trees.remove(&area);
            }
        }
        if let Some(key) = tree_choice(area) {
            controller.save_view_choice(key, tree);
        }
        self.refresh_lists(controller);
    }

    fn move_selection(&self, controller: &Rc<RepositoryController>, delta: isize) {
        let Some(selected) = self.selected() else {
            if let Some(first) = first_file(&self.state.borrow().lists) {
                self.select(controller, first.area, first.path);
            }
            return;
        };
        if let Some(path) = neighbour(&self.entries(selected.area), &selected.path, delta) {
            self.select(controller, selected.area, path);
            return;
        }
        let position = AREAS
            .iter()
            .position(|area| *area == selected.area)
            .unwrap_or_default();
        let others: Vec<ChangeArea> = if delta > 0 {
            AREAS[position + 1..].to_vec()
        } else {
            AREAS[..position].iter().rev().copied().collect()
        };
        for area in others {
            let entries = self.entries(area);
            if let Some(path) = neighbour(&entries, "", delta) {
                self.select(controller, area, path);
                return;
            }
        }
    }

    fn show_empty(&self, controller: &Rc<RepositoryController>) {
        let ui = global(controller);
        let state = self.state.borrow();
        ui.set_has_file(false);
        if !state.loaded {
            ui.set_diff_empty_title("Loading changes…".into());
            ui.set_diff_empty_message(SharedString::new());
        } else if state.lists.total() == 0 {
            ui.set_diff_empty_title("No local changes".into());
            ui.set_diff_empty_message(
                "Edits, new files and deletions in this worktree appear here as you make them."
                    .into(),
            );
        } else {
            ui.set_diff_empty_title("No file selected".into());
            ui.set_diff_empty_message("Select a file to see its changes.".into());
        }
    }

    fn load_diff(&self, controller: &Rc<RepositoryController>, keep: bool) {
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let Some((area, file)) = self.selected_file() else {
            self.diff.clear();
            self.state.borrow_mut().shown = None;
            self.show_empty(controller);
            return;
        };
        let ui = global(controller);
        let mode = if area == ChangeArea::Unstaged && file.status == ChangeStatus::Untracked {
            ("Untracked", Tone::Info)
        } else {
            match area {
                ChangeArea::Conflicted => ("Conflicted", Tone::Danger),
                ChangeArea::Unstaged => ("Unstaged", Tone::Warning),
                ChangeArea::Staged => ("Staged", Tone::Success),
            }
        };
        ui.set_has_file(true);
        ui.set_file_name(file.name().into());
        ui.set_file_directory(file.directory().into());
        ui.set_file_status(view_status(file.status));
        ui.set_file_mode(mode.0.into());
        ui.set_file_mode_tone(mode.1);
        ui.set_file_actions(actions(&file_actions(area)));
        let same =
            self.state.borrow().shown.as_ref().is_some_and(|shown| {
                shown.selected.area == area && shown.selected.path == file.path
            });
        if !same {
            self.diff.clear();
            self.state.borrow_mut().shown = None;
            ui.set_diff_loading(true);
            ui.set_diff_scroll_x(0.0);
            ui.set_diff_scroll_y(0.0);
            self.refresh_patch_actions(controller);
        }
        let request = DiffLoad {
            area,
            file,
            context_lines: usize::try_from(ui.get_diff_context_lines()).unwrap_or(3),
            ignore_whitespace: ui.get_diff_ignore_whitespace(),
        };
        let repository = Arc::clone(controller.repository());
        let weak = Rc::downgrade(controller);
        controller.spawn(
            move || {
                let result = request.load(&repository);
                (request, result)
            },
            move |(request, result)| {
                if let Some(controller) = weak.upgrade() {
                    controller
                        .changes
                        .diff_loaded(&controller, generation, request, result, keep);
                }
            },
        );
    }

    fn diff_loaded(
        &self,
        controller: &Rc<RepositoryController>,
        generation: u64,
        load: DiffLoad,
        result: gitrooter_git::Result<Diff>,
        keep: bool,
    ) {
        if generation != self.generation.get() {
            return;
        }
        let selected = Selected {
            area: load.area,
            path: load.file.path.clone(),
        };
        let ui = global(controller);
        ui.set_diff_loading(false);
        let diff = match result {
            Ok(diff) => diff,
            Err(error) => {
                self.diff.clear();
                self.state.borrow_mut().shown = None;
                ui.set_diff_empty_title("Could not load the diff".into());
                ui.set_diff_empty_message(error.to_string().into());
                self.refresh_patch_actions(controller);
                return;
            }
        };
        let (unchanged, same_file) = {
            let state = self.state.borrow();
            let same_file = state
                .shown
                .as_ref()
                .is_some_and(|shown| shown.selected == selected);
            let unchanged = same_file
                && state
                    .shown
                    .as_ref()
                    .is_some_and(|shown| *shown.diff == diff);
            (unchanged, same_file)
        };
        if unchanged {
            if let Some(shown) = self.state.borrow_mut().shown.as_mut() {
                shown.load = load;
            }
            return;
        }
        let scroll = (keep && same_file).then(|| (ui.get_diff_scroll_x(), ui.get_diff_scroll_y()));
        let diff = Arc::new(diff);
        self.diff.set_diff(Arc::clone(&diff));
        let summary = self.diff.summary();
        ui.set_diff_additions(count(summary.additions));
        ui.set_diff_deletions(count(summary.deletions));
        ui.set_diff_max_columns(count(summary.max_columns));
        ui.set_diff_gutter_digits(count(summary.gutter_digits));
        ui.set_diff_selected_lines(0);
        let empty = diff.files.is_empty();
        self.state.borrow_mut().shown = Some(Shown {
            selected,
            load,
            diff,
        });
        if empty {
            ui.set_diff_empty_title("No content changes".into());
            ui.set_diff_empty_message(
                "The file is empty or only its mode or line endings changed.".into(),
            );
        }
        if let Some((x, y)) = scroll {
            ui.set_diff_scroll_x(x);
            ui.set_diff_scroll_y(y);
        }
        self.refresh_patch_actions(controller);
    }

    fn refresh_patch_actions(&self, controller: &Rc<RepositoryController>) {
        let ui = global(controller);
        let state = self.state.borrow();
        let shown = state.shown.as_ref();
        let file = shown.and_then(|shown| shown.diff.files.first());
        let area = shown.map(|shown| shown.selected.area);
        let notice = match (area, file) {
            (Some(area), Some(file)) => patch_action::blocked_reason(area, file),
            _ => None,
        };
        let available: &[PatchOperation] = match (area, file, notice) {
            (Some(area), Some(file), None) if !file.hunks.is_empty() => operations(area),
            _ => &[],
        };
        ui.set_patch_notice(notice.unwrap_or_default().into());
        ui.set_show_hunk_actions(!available.is_empty());
        ui.set_hunk_actions(actions(
            &available
                .iter()
                .map(|operation| {
                    (
                        operation.id(),
                        operation.hunk_text().to_owned(),
                        operation.is_destructive(),
                    )
                })
                .collect::<Vec<_>>(),
        ));
        let selected = self.diff.selected_line_count();
        ui.set_diff_selected_lines(count(selected));
        let line_actions: Vec<(&str, String, bool)> = if selected > 0 {
            available
                .iter()
                .map(|operation| {
                    (
                        operation.id(),
                        operation.lines_text(selected),
                        operation.is_destructive(),
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        ui.set_line_actions(actions(&line_actions));
    }

    fn selection_changed(&self, controller: &Rc<RepositoryController>) {
        self.refresh_patch_actions(controller);
    }

    fn hunk_action(
        &self,
        controller: &Rc<RepositoryController>,
        operation: PatchOperation,
        hunk: HunkRef,
    ) {
        let selection = {
            let state = self.state.borrow();
            state
                .shown
                .as_ref()
                .and_then(|shown| hunk_selection(shown.diff.files.get(hunk.file)?, hunk))
        };
        if let Some(selection) = selection {
            self.apply_patch(controller, operation, &selection, "this hunk");
        }
    }

    fn line_action(&self, controller: &Rc<RepositoryController>, operation: PatchOperation) {
        if let Some(selection) = self.diff.selection() {
            let what = match selection.len() {
                1 => "the selected line".to_owned(),
                count => format!("the {count} selected lines"),
            };
            self.apply_patch(controller, operation, &selection, &what);
        }
    }

    fn apply_patch(
        &self,
        controller: &Rc<RepositoryController>,
        operation: PatchOperation,
        selection: &LineSelection,
        what: &str,
    ) {
        let prepared = {
            let state = self.state.borrow();
            let Some(shown) = state.shown.as_ref() else {
                return;
            };
            PreparedPatch::new(
                shown.load.clone(),
                Arc::clone(&shown.diff),
                selection.clone(),
                operation,
            )
            .map(|patch| (patch, shown.selected.path.clone()))
        };
        let (patch, path) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                controller.toasts().error(
                    &format!("Cannot {} {what}", operation.label().to_lowercase()),
                    &format!("{}.", capitalized(&error.to_string())),
                    "",
                );
                return;
            }
        };
        let label = format!("{} {what}", operation.label());
        let run = move |controller: &Rc<RepositoryController>| {
            controller.run_git_action(label, move |action| patch.apply(action.repository()));
        };
        if operation.is_destructive() {
            controller.confirm(
                Confirmation {
                    title: "Discard changes?".to_owned(),
                    message: format!(
                        "Discard {what} in {path}? The change is removed from the file on disk and cannot be undone."
                    ),
                    confirm_text: "Discard".to_owned(),
                    danger: true,
                },
                run,
            );
        } else {
            run(controller);
        }
    }

    fn context_requested(
        &self,
        controller: &Rc<RepositoryController>,
        area: ChangeArea,
        row: &ChangesRow,
    ) {
        let target = MenuTarget {
            area,
            key: row.key.to_string(),
            folder: row.folder,
        };
        let items = if row.folder {
            let action = toggle_action(area);
            let text = match action {
                FileAction::Stage => "Stage folder",
                _ => "Unstage folder",
            };
            vec![MenuItem::Action {
                action,
                text: text.to_owned(),
                shortcut: None,
            }]
        } else {
            self.select(controller, area, target.key.clone());
            let state = self.state.borrow();
            match state.lists.find(area, &target.key) {
                Some(file) => menu_items(area, file),
                None => Vec::new(),
            }
        };
        self.state.borrow_mut().menu_target = Some(target);
        global(controller).set_menu_entries(menu_entries(&items));
    }

    fn menu_activated(&self, controller: &Rc<RepositoryController>, id: &str) -> Option<String> {
        let target = self.state.borrow_mut().menu_target.take()?;
        let action = FileAction::from_id(id)?;
        if target.folder {
            let paths: Vec<String> = self
                .state
                .borrow()
                .lists
                .list(target.area)
                .iter()
                .filter(|file| file.path.starts_with(&target.key))
                .flat_map(|file| file_paths(file, target.area))
                .collect();
            match action {
                FileAction::Stage => controller.run_git_action("Stage folder", move |git| {
                    git.repository().stage_paths(&paths)
                }),
                FileAction::Unstage => controller.run_git_action("Unstage folder", move |git| {
                    git.repository().unstage_paths(&paths)
                }),
                _ => {}
            }
            return None;
        }
        self.select(controller, target.area, target.key);
        self.file_action(controller, action)
    }

    fn file_action(
        &self,
        controller: &Rc<RepositoryController>,
        action: FileAction,
    ) -> Option<String> {
        let (area, file) = self.selected_file()?;
        let work_dir = controller.work_dir();
        let full_path = absolute(&work_dir, &file.path);
        let path = file.path.clone();
        let paths = file_paths(&file, area);
        match action {
            FileAction::Stage => {
                controller.run_git_action("Stage", move |git| git.repository().stage_paths(&paths))
            }
            FileAction::Unstage => controller
                .run_git_action("Unstage", move |git| git.repository().unstage_paths(&paths)),
            FileAction::Discard => self.discard(controller, area, &file, paths),
            FileAction::IgnoreFile => self.ignore(controller, &work_dir, file_pattern(&path)),
            FileAction::IgnoreExtension => {
                if let Some(pattern) = extension_pattern(&path) {
                    self.ignore(controller, &work_dir, pattern);
                }
            }
            FileAction::Open => open_path(controller, &full_path, "Could not open the file"),
            FileAction::ShowInFolder => {
                let folder = full_path.parent().unwrap_or(&work_dir).to_path_buf();
                open_path(controller, &folder, "Could not open the folder");
            }
            FileAction::CopyPath => return Some(path),
            FileAction::DiffTool => run_external(
                controller,
                work_dir,
                diff_tool_args(&path, area == ChangeArea::Staged),
                "Could not open the diff tool",
            ),
            FileAction::UseOurs | FileAction::UseTheirs => {
                let (side, name) = if action == FileAction::UseOurs {
                    (ConflictSide::Ours, "ours")
                } else {
                    (ConflictSide::Theirs, "theirs")
                };
                controller.confirm(
                    Confirmation {
                        title: format!("Use {name}?"),
                        message: format!(
                            "Replace {path} with the {name} version and mark it resolved? Edits made to the conflicted file are lost."
                        ),
                        confirm_text: format!("Use {name}"),
                        danger: true,
                    },
                    move |controller| {
                        controller.run_git_action(format!("Use {name}"), move |git| {
                            git.repository().resolve_with(&path, side)
                        });
                    },
                );
            }
            FileAction::MarkResolved => mark_resolved(controller, path),
            FileAction::MergeTool => run_external(
                controller,
                work_dir,
                merge_tool_args(&path),
                "Could not open the merge tool",
            ),
        }
        None
    }

    fn discard(
        &self,
        controller: &Rc<RepositoryController>,
        area: ChangeArea,
        file: &FileChange,
        paths: Vec<String>,
    ) {
        let message = discard_message(area, file);
        controller.confirm(
            Confirmation {
                title: "Discard changes?".to_owned(),
                message,
                confirm_text: "Discard".to_owned(),
                danger: true,
            },
            move |controller| {
                controller.run_git_action("Discard changes", move |git| {
                    if area == ChangeArea::Staged {
                        git.repository().unstage_paths(&paths)?;
                    }
                    git.repository().discard_paths(&paths)
                });
            },
        );
    }

    fn ignore(&self, controller: &Rc<RepositoryController>, work_dir: &Path, pattern: String) {
        match append_pattern(work_dir, &pattern) {
            Ok(true) => controller
                .toasts()
                .success("Ignored", &format!("Added {pattern} to .gitignore.")),
            Ok(false) => controller.toasts().info(
                "Already ignored",
                &format!("{pattern} is already in .gitignore."),
            ),
            Err(error) => {
                controller
                    .toasts()
                    .error("Could not update .gitignore", &error.to_string(), "")
            }
        }
        controller.reload(ReloadKind::Status);
    }

    fn stage_all(&self, controller: &Rc<RepositoryController>) {
        let (conflicted, paths) = {
            let state = self.state.borrow();
            let paths: Vec<String> = state
                .lists
                .unstaged
                .iter()
                .map(|file| file.path.clone())
                .collect();
            (!state.lists.conflicted.is_empty(), paths)
        };
        if conflicted {
            controller.run_git_action("Stage all", move |git| git.repository().stage_paths(&paths));
        } else {
            controller.run_git_action("Stage all", |git| git.repository().stage_all());
        }
    }

    fn refresh_commit(&self, controller: &Rc<RepositoryController>) {
        let ui = global(controller);
        let summary = ui.get_summary();
        let amend = ui.get_amend();
        let (staged, conflicts, busy) = {
            let state = self.state.borrow();
            (
                state.lists.staged.len(),
                state.lists.conflicted.len(),
                state.committing,
            )
        };
        let reason = blocked_reason(&CommitInput {
            summary: &summary,
            amend,
            staged,
            conflicts,
            busy,
        });
        let snapshot = controller.snapshot();
        let has_head = snapshot
            .status
            .as_ref()
            .is_some_and(|status| status.head.is_some());
        let has_remote = snapshot
            .remotes
            .as_ref()
            .is_some_and(|remotes| !remotes.is_empty());
        drop(snapshot);
        ui.set_counter_text(counter_text(&summary).into());
        ui.set_summary_too_long(summary_too_long(&summary));
        ui.set_can_commit(reason.is_none());
        ui.set_commit_hint(reason.unwrap_or_default().into());
        ui.set_commit_label(commit_label(staged, amend).into());
        ui.set_can_amend(has_head || amend);
        ui.set_can_push(has_remote);
        ui.set_committing(busy);
    }

    fn amend_toggled(&self, controller: &Rc<RepositoryController>, amend: bool) {
        let ui = global(controller);
        if !amend {
            let draft = {
                let mut state = self.state.borrow_mut();
                state.amending = None;
                state.draft.take()
            };
            if let Some((summary, description)) = draft {
                ui.set_summary(summary.into());
                ui.set_description(description.into());
            }
            self.refresh_commit(controller);
            return;
        }
        let Some(head) = head_commit(controller) else {
            ui.set_amend(false);
            self.refresh_commit(controller);
            return;
        };
        {
            let mut state = self.state.borrow_mut();
            state.draft = Some((ui.get_summary().into(), ui.get_description().into()));
            state.amending = Some(Amending {
                head: head.clone(),
                loaded: None,
            });
        }
        self.refresh_commit(controller);
        let repository = Arc::clone(controller.repository());
        let weak = Rc::downgrade(controller);
        controller.spawn(
            move || {
                let details = repository.commit_details(&head);
                (head, details)
            },
            move |(head, details)| {
                if let Some(controller) = weak.upgrade() {
                    controller
                        .changes
                        .amended_commit_loaded(&controller, &head, details);
                }
            },
        );
    }

    fn amended_commit_loaded(
        &self,
        controller: &Rc<RepositoryController>,
        head: &CommitId,
        details: gitrooter_git::Result<CommitDetails>,
    ) {
        let message = match details {
            Ok(details) => split_message(&details.message),
            Err(error) => {
                controller
                    .toasts()
                    .error("Could not read the last commit", &error.to_string(), "");
                return;
            }
        };
        {
            let mut state = self.state.borrow_mut();
            let Some(amending) = state
                .amending
                .as_mut()
                .filter(|amending| amending.head == *head)
            else {
                return;
            };
            amending.loaded = Some(message.clone());
        }
        let ui = global(controller);
        ui.set_summary(message.0.into());
        ui.set_description(message.1.into());
        self.refresh_commit(controller);
    }

    fn stop_outdated_amend(&self, controller: &Rc<RepositoryController>) {
        let head = head_commit(controller);
        let (amending, draft) = {
            let mut state = self.state.borrow_mut();
            let outdated = !state.committing
                && state
                    .amending
                    .as_ref()
                    .is_some_and(|amending| head.as_ref() != Some(&amending.head));
            if !outdated {
                return;
            }
            (state.amending.take(), state.draft.take())
        };
        let ui = global(controller);
        let (summary, description) = message_after_amend_stopped(
            (ui.get_summary().into(), ui.get_description().into()),
            amending.and_then(|amending| amending.loaded),
            draft,
        );
        ui.set_summary(summary.into());
        ui.set_description(description.into());
        ui.set_amend(false);
        let now = match &head {
            Some(head) => format!("The last commit is now {}", head.short()),
            None => "The last commit is gone".to_owned(),
        };
        controller.toasts().error(
            "Amend was turned off",
            &format!("{now}. Turn Amend on again to change it."),
            "",
        );
    }

    fn commit(&self, controller: &Rc<RepositoryController>, push: bool) {
        self.refresh_commit(controller);
        let ui = global(controller);
        if !ui.get_can_commit() {
            return;
        }
        let Some(message) = commit_message(&ui.get_summary(), &ui.get_description()) else {
            return;
        };
        let amended = self
            .state
            .borrow()
            .amending
            .as_ref()
            .map(|amending| amending.head.clone());
        let amend = amended.is_some();
        if amend != ui.get_amend() {
            return;
        }
        let sign_off = ui.get_sign_off();
        self.state.borrow_mut().committing = true;
        self.refresh_commit(controller);
        let label = if amend { "Amend commit" } else { "Commit" };
        controller.run_git_action_then(
            label,
            move |git| {
                let repository = git.repository();
                let branch = repository.head_state()?.branch;
                let id = match &amended {
                    Some(head) => repository.commit_amend_expecting(head, &message, sign_off)?,
                    None => repository.commit(&message, false, sign_off)?,
                };
                Ok((id, branch))
            },
            move |controller, result| {
                let view = &controller.changes;
                view.state.borrow_mut().committing = false;
                if let Ok((id, branch)) = result {
                    let ui = global(controller);
                    let summary = ui.get_summary().trim().to_owned();
                    ui.set_summary(SharedString::new());
                    ui.set_description(SharedString::new());
                    ui.set_amend(false);
                    {
                        let mut state = view.state.borrow_mut();
                        state.draft = None;
                        state.amending = None;
                    }
                    controller.toasts().success(
                        if amend { "Amended" } else { "Committed" },
                        &format!("{} {summary}", id.short()),
                    );
                    if push {
                        controller.push_branch(branch);
                    }
                }
                view.refresh_commit(controller);
            },
        );
    }
}

impl RepositoryView for ChangesView {
    fn start(&self) {
        if let Some(controller) = self.controller.upgrade() {
            self.setup(&controller);
        }
    }

    fn on_reloaded(&self, kind: ReloadKind) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        match kind {
            ReloadKind::Status => self.status_changed(&controller),
            ReloadKind::Remotes | ReloadKind::Info => self.refresh_commit(&controller),
            _ => {}
        }
    }
}

fn head_commit(controller: &RepositoryController) -> Option<CommitId> {
    controller
        .snapshot()
        .status
        .as_ref()
        .and_then(|status| status.head.clone())
}

fn message_after_amend_stopped(
    current: (String, String),
    loaded: Option<(String, String)>,
    draft: Option<(String, String)>,
) -> (String, String) {
    if loaded.as_ref() == Some(&current) {
        draft.unwrap_or_default()
    } else {
        current
    }
}

fn next_selection(
    previous: &ChangeLists,
    current: &ChangeLists,
    selected: &Selected,
) -> Option<Selected> {
    if let Some(path) = replacement(
        previous.list(selected.area),
        current.list(selected.area),
        &selected.path,
    ) {
        return Some(Selected {
            area: selected.area,
            path,
        });
    }
    AREAS
        .into_iter()
        .find(|area| current.find(*area, &selected.path).is_some())
        .map(|area| Selected {
            area,
            path: selected.path.clone(),
        })
}

fn first_file(lists: &ChangeLists) -> Option<Selected> {
    AREAS.into_iter().find_map(|area| {
        lists.list(area).first().map(|file| Selected {
            area,
fn tree_choice(area: ChangeArea) -> Option<&'static str> {
    match area {
        ChangeArea::Unstaged => Some(UNSTAGED_TREE),
        ChangeArea::Staged => Some(STAGED_TREE),
        ChangeArea::Conflicted => None,
    }
}

fn conflict_sides(controller: &Rc<RepositoryController>, path: &str) -> ConflictSides {
    controller
        .snapshot()
        .status
        .as_ref()
        .and_then(|status| status.files.iter().find(|file| file.path == path))
        .map_or(
            ConflictSides {
                ours: true,
                theirs: true,
            },
            ConflictSides::of,
        )
}

fn side_confirmation(path: &str, name: &str, exists: bool) -> Confirmation {
    if exists {
        return Confirmation {
            title: format!("Use {name}?"),
            message: format!(
                "Replace {path} with the version from “{name}” and mark it resolved? Edits made to the conflicted file are lost."
            ),
            confirm_text: format!("Use {name}"),
            danger: true,
        };
    }
    Confirmation {
        title: format!("Delete {path}?"),
        message: format!(
            "“{name}” does not have this file, so using that side deletes {path} and marks the conflict resolved."
        ),
        confirm_text: "Delete file".to_owned(),
        danger: true,
    }
}

            path: file.path.clone(),
        })
    })
}

fn mark_resolved(controller: &Rc<RepositoryController>, path: String) {
    let repository = Arc::clone(controller.repository());
    let checked = path.clone();
    let weak = Rc::downgrade(controller);
    controller.spawn(
        move || repository.has_conflict_markers(&checked),
        move |result| {
            let Some(controller) = weak.upgrade() else {
                return;
            };
            if !matches!(result, Ok(false)) {
                let message = match result {
                    Err(error) => format!("{path} could not be checked for conflict markers: {error}"),
                    _ => format!(
                        "{path} still contains conflict markers such as <<<<<<<. They would become part of the commit."
                    ),
                };
                controller.confirm(
                    Confirmation {
                        title: "Mark as resolved anyway?".to_owned(),
                        message,
                        confirm_text: "Mark resolved".to_owned(),
                        danger: true,
                    },
                    move |controller| run_mark_resolved(controller, path),
                );
                return;
            }
            run_mark_resolved(&controller, path);
        },
    );
}

fn run_mark_resolved(controller: &Rc<RepositoryController>, path: String) {
    controller.run_git_action("Mark resolved", move |git| {
        git.repository().mark_resolved(&path)
    });
}

fn file_actions(area: ChangeArea) -> Vec<(&'static str, String, bool)> {
    match area {
        ChangeArea::Unstaged => vec![
            (FileAction::Stage.id(), "Stage file".to_owned(), false),
            (FileAction::Discard.id(), "Discard…".to_owned(), true),
        ],
        ChangeArea::Staged => vec![(FileAction::Unstage.id(), "Unstage file".to_owned(), false)],
        ChangeArea::Conflicted => vec![(
            FileAction::MarkResolved.id(),
            "Mark resolved".to_owned(),
            false,
        )],
    }
}

fn file_paths(file: &FileChange, area: ChangeArea) -> Vec<String> {
    let mut paths = vec![file.path.clone()];
    if area == ChangeArea::Staged
        && let Some(original) = &file.original_path
    {
        paths.push(original.clone());
    }
    paths
}

fn discard_message(area: ChangeArea, file: &FileChange) -> String {
    let path = &file.path;
    match (area, file.status) {
        (ChangeArea::Unstaged, ChangeStatus::Untracked) => {
            format!("Delete {path}? The file is not tracked by Git and cannot be recovered.")
        }
        (ChangeArea::Unstaged, ChangeStatus::Added | ChangeStatus::Renamed) => format!(
            "Delete {path}? Only its name was added to Git, not its contents, so the file cannot be recovered."
        ),
        (ChangeArea::Staged, _) => {
            format!("Discard all changes to {path}, staged and unstaged? This cannot be undone.")
        }
        _ => format!("Discard the unstaged changes to {path}? This cannot be undone."),
    }
}

fn actions(items: &[(&str, String, bool)]) -> ModelRc<DiffViewAction> {
    let actions: Vec<DiffViewAction> = items
        .iter()
        .map(|(id, text, danger)| DiffViewAction {
            id: (*id).into(),
            text: text.as_str().into(),
            danger: *danger,
        })
        .collect();
    ModelRc::from(Rc::new(VecModel::from(actions)) as Rc<dyn Model<Data = DiffViewAction>>)
}

fn menu_entries(items: &[MenuItem]) -> ModelRc<MenuEntry> {
    let entries: Vec<MenuEntry> = items
        .iter()
        .map(|item| match item {
            MenuItem::Action {
                action,
                text,
                shortcut,
            } => MenuEntry {
                id: action.id().into(),
                text: text.as_str().into(),
                icon: Image::default(),
                shortcut: ModelRc::from(Rc::new(VecModel::from(
                    shortcut
                        .iter()
                        .map(|key| SharedString::from(*key))
                        .collect::<Vec<_>>(),
                )) as Rc<dyn Model<Data = SharedString>>),
                disabled: false,
                danger: action.is_destructive(),
                separator: false,
            },
            MenuItem::Separator => MenuEntry {
                separator: true,
                ..MenuEntry::default()
            },
        })
        .collect();
    ModelRc::from(Rc::new(VecModel::from(entries)) as Rc<dyn Model<Data = MenuEntry>>)
}

fn absolute(work_dir: &Path, path: &str) -> PathBuf {
    path.split('/')
        .filter(|part| !part.is_empty())
        .fold(work_dir.to_path_buf(), |full, part| full.join(part))
}

fn open_path(controller: &Rc<RepositoryController>, path: &Path, title: &str) {
    if let Err(error) = open_folder(path) {
        controller.toasts().error(title, &error.to_string(), "");
    }
}

fn run_external(
    controller: &Rc<RepositoryController>,
    work_dir: PathBuf,
    args: Vec<String>,
    title: &'static str,
) {
    let repository = Arc::clone(controller.repository());
    let weak = Rc::downgrade(controller);
    controller.spawn(
        move || run_tool(&repository, &work_dir, &args),
        move |result| {
            let Some(controller) = weak.upgrade() else {
                return;
            };
            if let Err(error) = result {
                controller.toasts().error(
                    title,
                    "Git could not start the tool. Set diff.tool or merge.tool in your Git config.",
                    &error,
                );
            }
            controller.reload(ReloadKind::Status);
        },
    );
}

fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

fn global(controller: &RepositoryController) -> ChangesViewState<'_> {
    controller.component().global::<ChangesViewState>()
}

fn handler0(
    weak: &Weak<RepositoryController>,
    action: impl Fn(&ChangesView, &Rc<RepositoryController>) + 'static,
) -> impl FnMut() + 'static {
    let weak = weak.clone();
    move || {
        if let Some(controller) = weak.upgrade() {
            action(&controller.changes, &controller);
        }
    }
}

fn handler1<A>(
    weak: &Weak<RepositoryController>,
    action: impl Fn(&ChangesView, &Rc<RepositoryController>, A) + 'static,
) -> impl FnMut(A) + 'static {
    let weak = weak.clone();
    move |first| {
        if let Some(controller) = weak.upgrade() {
            action(&controller.changes, &controller, first);
        }
    }
}

fn handler2<A, B>(
    weak: &Weak<RepositoryController>,
    action: impl Fn(&ChangesView, &Rc<RepositoryController>, A, B) + 'static,
) -> impl FnMut(A, B) + 'static {
    let weak = weak.clone();
    move |first, second| {
        if let Some(controller) = weak.upgrade() {
            action(&controller.changes, &controller, first, second);
        }
    }
}

fn handler3<A, B, C>(
    weak: &Weak<RepositoryController>,
    action: impl Fn(&ChangesView, &Rc<RepositoryController>, A, B, C) + 'static,
) -> impl FnMut(A, B, C) + 'static {
    let weak = weak.clone();
    move |first, second, third| {
        if let Some(controller) = weak.upgrade() {
            action(&controller.changes, &controller, first, second, third);
        }
    }
}

fn index(value: i32) -> usize {
    usize::try_from(value).unwrap_or_default()
}

fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use file_list::split_path;

    fn lists(unstaged: &[&str], staged: &[&str]) -> ChangeLists {
        let files = |paths: &[&str]| {
            paths
                .iter()
                .map(|path| FileChange {
                    path: (*path).to_owned(),
                    original_path: None,
                    status: ChangeStatus::Modified,
                })
                .collect()
        };
        ChangeLists {
            conflicted: Vec::new(),
            unstaged: files(unstaged),
            staged: files(staged),
        }
    }

    fn selected(area: ChangeArea, path: &str) -> Selected {
        Selected {
            area,
            path: path.to_owned(),
        }
    }

    #[test]
    fn selection_follows_live_updates() {
        let before = lists(&["a", "b", "c"], &[]);
        let same = lists(&["a", "b", "c"], &[]);
        assert_eq!(
            next_selection(&before, &same, &selected(ChangeArea::Unstaged, "b")),
            Some(selected(ChangeArea::Unstaged, "b"))
        );
        let staged_b = lists(&["a", "c"], &["b"]);
        assert_eq!(
            next_selection(&before, &staged_b, &selected(ChangeArea::Unstaged, "b")),
            Some(selected(ChangeArea::Unstaged, "c"))
        );
        let all_staged = lists(&[], &["a", "b", "c"]);
        assert_eq!(
            next_selection(&before, &all_staged, &selected(ChangeArea::Unstaged, "b")),
            Some(selected(ChangeArea::Staged, "b"))
        );
        assert_eq!(
            next_selection(
                &before,
                &lists(&[], &[]),
                &selected(ChangeArea::Unstaged, "b")
            ),
            None
        );
    }

    #[test]
    fn picks_the_first_file_conflicts_first() {
        assert_eq!(first_file(&lists(&[], &[])), None);
        assert_eq!(
            first_file(&lists(&[], &["s"])),
            Some(selected(ChangeArea::Staged, "s"))
        );
        let mut with_conflict = lists(&["u"], &[]);
        with_conflict.conflicted.push(FileChange {
            path: "c".to_owned(),
            original_path: None,
            status: ChangeStatus::Conflicted,
        });
        assert_eq!(
            first_file(&with_conflict),
            Some(selected(ChangeArea::Conflicted, "c"))
        );
    }

    #[test]
    fn maps_areas_to_file_buttons_and_paths() {
        let ids: Vec<&str> = file_actions(ChangeArea::Unstaged)
            .iter()
            .map(|(id, _, _)| *id)
            .collect();
        assert_eq!(ids, ["stage", "discard"]);
        assert_eq!(file_actions(ChangeArea::Staged)[0].0, "unstage");
        assert_eq!(file_actions(ChangeArea::Conflicted)[0].0, "mark-resolved");
        let renamed = FileChange {
            path: "new.txt".to_owned(),
            original_path: Some("old.txt".to_owned()),
            status: ChangeStatus::Renamed,
        };
        assert_eq!(
            file_paths(&renamed, ChangeArea::Staged),
            ["new.txt", "old.txt"]
        );
        assert_eq!(file_paths(&renamed, ChangeArea::Unstaged), ["new.txt"]);
    }

    #[test]
    fn discarding_files_git_has_no_contents_of_warns_about_losing_them() {
        let message = |area, status| {
            discard_message(
                area,
                &FileChange {
                    path: "new.txt".to_owned(),
                    original_path: None,
                    status,
                },
            )
        };
        for status in [
            ChangeStatus::Untracked,
            ChangeStatus::Added,
            ChangeStatus::Renamed,
        ] {
            let text = message(ChangeArea::Unstaged, status);
            assert!(text.starts_with("Delete new.txt?"), "{text}");
            assert!(text.contains("cannot be recovered"), "{text}");
        }
        assert!(message(ChangeArea::Unstaged, ChangeStatus::Modified).contains("unstaged changes"));
        assert!(message(ChangeArea::Staged, ChangeStatus::Added).contains("staged and unstaged"));
    }

    #[test]
    fn stopping_an_amend_restores_the_draft_unless_the_message_was_edited() {
        let text = |summary: &str| (summary.to_owned(), String::new());
        assert_eq!(
            message_after_amend_stopped(text("old"), Some(text("old")), Some(text("draft"))),
            text("draft")
        );
        assert_eq!(
            message_after_amend_stopped(text("edited"), Some(text("old")), Some(text("draft"))),
            text("edited")
        );
        assert_eq!(
            message_after_amend_stopped(text("draft"), None, Some(text("draft"))),
            text("draft")
        );
    }

    #[test]
    fn builds_paths_inside_the_work_dir() {
        let full = absolute(Path::new("root"), "a/b/c.txt");
        assert_eq!(full, Path::new("root").join("a").join("b").join("c.txt"));
        assert_eq!(capitalized("no lines"), "No lines");
        assert_eq!(split_path("a/b.txt"), ("a", "b.txt"));
    }
}
