mod actions;
mod anchor;
mod dates;
mod details;
mod graph_paths;
mod query;
mod rows;

use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gitrooter_git::{
    CommitDetails, CommitId, Diff, DiffRequest, DiffTarget, GraphRow, Head, HeadState, LogPage,
    RefLabel,
};
use slint::{ComponentHandle, Model, ModelRc, Timer, VecModel};

use crate::diff_view::{DiffLayout, DiffViewController};
use crate::windows::WindowController;
use crate::windows::repository::system_open::open_folder;
use crate::windows::repository::{
    ReloadKind, RepositoryController, RepositorySnapshot, RepositoryView,
};
use crate::{DiffViewFile, HistoryRow, HistoryViewState, WorkspaceTab};

use actions::RefClick;
use anchor::{anchor_shift, first_visible, shifted_scroll};
use details::{commit_view, file_view};
use graph_paths::GraphScale;
use query::{
    HistoryFilter, RefSource, Scope, local_branch_names, matching_scopes, scope_index, scope_items,
    scope_named,
};
use rows::HistoryRows;

const PAGE_SIZE: usize = 500;
const PAGE_GROWTH: usize = 4;
const PREFETCH_ROWS: usize = 200;
const SEARCH_DELAY: Duration = Duration::from_millis(250);
const RELOAD_DELAY: Duration = Duration::from_millis(100);
const DETAILS_DELAY: Duration = Duration::from_millis(60);
const MIN_LANES: usize = 6;
const MAX_LANES: usize = 12;
const SPLIT: &str = "history-split";
const WRAP: &str = "history-wrap";
const DETAILS: &str = "history-details";
const DETAILS_RIGHT: &str = "history-details-right";
const SPLITTER_PREFIX: &str = "history-";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Selection {
    Uncommitted,
    Commit(CommitId),
}

#[derive(Default)]
struct HistoryState {
    filter: HistoryFilter,
    start: Vec<String>,
    branch_names: Vec<String>,
    refs_signature: Option<u64>,
    has_more: bool,
    loading: bool,
    generation: u64,
    selection: Option<Selection>,
    pending: Option<CommitId>,
    details: Option<CommitDetails>,
    details_generation: u64,
    file: Option<usize>,
    diff_generation: u64,
    menu_commit: Option<GraphRow>,
    menu_head: Option<HeadState>,
    menu_ref: Option<(RefLabel, GraphRow)>,
    ref_click: Option<RefClick>,
}

pub struct HistoryView {
    controller: Weak<RepositoryController>,
    rows: Rc<HistoryRows>,
    diff: Rc<DiffViewController>,
    state: RefCell<HistoryState>,
    reveal: Cell<i32>,
    stale: Cell<bool>,
    search_timer: Timer,
    reload_timer: Timer,
    details_timer: Timer,
}

impl HistoryView {
    pub fn new(controller: Weak<RepositoryController>) -> HistoryView {
        HistoryView {
            controller,
            rows: Rc::new(HistoryRows::default()),
            diff: DiffViewController::new(),
            state: RefCell::new(HistoryState::default()),
            reveal: Cell::new(0),
            stale: Cell::new(false),
            search_timer: Timer::default(),
            reload_timer: Timer::default(),
            details_timer: Timer::default(),
        }
    }

    pub fn selected_commit(&self) -> Option<CommitId> {
        match &self.state.borrow().selection {
            Some(Selection::Commit(id)) => Some(id.clone()),
            _ => None,
        }
    }

    fn bind(&self, controller: &Rc<RepositoryController>) {
        let ui = state_of(controller);
        let weak = &self.controller;
        ui.on_scope_selected(handler(
            weak,
            |view, controller, name: slint::SharedString| {
                view.scope_selected(controller, &name);
            },
        ));
        ui.on_scope_filter_edited(handler(
            weak,
            |view, controller, _text: slint::SharedString| {
                view.show_scope_matches(controller);
            },
        ));
        ui.on_search_edited(handler(
            weak,
            |view, controller, _text: slint::SharedString| {
                view.search_edited(controller);
            },
        ));
        ui.on_remotes_toggled(handler(weak, |view, controller, show: bool| {
            view.remotes_toggled(controller, show);
        }));
        ui.on_row_selected(handler(weak, |view, controller, index: i32| {
            view.select_row(controller, index);
        }));
        let opened = self.controller.clone();
        ui.on_uncommitted_opened(move || {
            with_view(&opened, |_, controller| {
                controller.select_tab(WorkspaceTab::Changes);
            });
        });
        ui.on_parent_clicked(handler(
            weak,
            |view, controller, id: slint::SharedString| {
                view.parent_clicked(controller, &id);
            },
        ));
        ui.on_file_selected(handler(weak, |view, controller, index: i32| {
            view.select_file(controller, index);
        }));
        ui.on_commit_context_requested(handler(weak, |view, controller, index: i32| {
            view.commit_context(controller, index);
        }));
        ui.on_commit_action(handler(
            weak,
            |view, controller, id: slint::SharedString| {
                view.commit_action(controller, &id);
            },
        ));
        ui.on_ref_action(handler(
            weak,
            |view, controller, id: slint::SharedString| {
                view.ref_action(controller, &id);
            },
        ));
        ui.on_details_toggled(handler(weak, |view, controller, visible: bool| {
            view.details_toggled(controller, visible);
        }));
        ui.on_details_moved(handler(weak, |_, controller, right: bool| {
            controller.save_view_choice(DETAILS_RIGHT, right);
        }));
        ui.on_diff_wrap_toggled(handler(weak, |_, controller, wrap: bool| {
            controller.save_view_choice(WRAP, wrap);
        }));
        ui.on_diff_layout_toggled(handler(weak, |view, controller, side_by_side: bool| {
            view.diff.set_layout(DiffLayout::for_split(side_by_side));
            controller.save_view_choice(SPLIT, side_by_side);
        }));
        let cleared = self.controller.clone();
        ui.on_diff_selection_cleared(move || {
            with_view(&cleared, |view, controller| {
                view.diff.clear_selection();
                state_of(controller).set_diff_selected_lines(0);
            });
        });
        ui.on_diff_file_toggled(handler(weak, |view, _, file: i32| {
            view.diff.toggle_file(index(file));
        }));
        ui.on_diff_open_file(handler(weak, |view, controller, file: i32| {
            view.open_file(controller, index(file));
        }));
        ui.on_diff_context_lines_changed(handler(weak, |view, controller, _lines: i32| {
            view.reload_diff(controller);
        }));
        ui.on_diff_ignore_whitespace_changed(handler(weak, |view, controller, _ignore: bool| {
            view.reload_diff(controller);
        }));

        let weak = self.controller.clone();
        ui.on_rows_shown(move |first, count| {
            with_view(&weak, |view, controller| {
                view.rows_shown(controller, index(first) + index(count));
            });
        });
        let weak = self.controller.clone();
        ui.on_ref_context_requested(move |row, label| {
            with_view(&weak, |view, controller| {
                view.ref_context(controller, row, label);
            });
        });
        let weak = self.controller.clone();
        ui.on_ref_clicked(move |row, label| {
            with_view(&weak, |view, controller| {
                view.ref_clicked(controller, row, label);
            });
        });
        let weak = self.controller.clone();
        ui.on_pane_resized(move |key, size| {
            if let Some(controller) = weak.upgrade() {
                controller.update_window_state(|state| {
                    state
                        .splitter_positions
                        .insert(format!("{SPLITTER_PREFIX}{key}"), size);
                });
            }
        });
        let weak = self.controller.clone();
        ui.on_diff_gutter_pressed(move |row, side, extend| {
            with_view(&weak, |view, controller| {
                view.diff.press(index(row), side, extend);
                state_of(controller)
                    .set_diff_selected_lines(count(view.diff.selected_line_count()));
            });
        });
        let weak = self.controller.clone();
        ui.on_diff_gutter_dragged(move |row, side| {
            with_view(&weak, |view, controller| {
                view.diff.drag(index(row), side);
                state_of(controller)
                    .set_diff_selected_lines(count(view.diff.selected_line_count()));
            });
        });
        let weak = self.controller.clone();
        ui.on_diff_copy_selection(move || {
            weak.upgrade()
                .map(|controller| controller.history.diff.selected_text().into())
                .unwrap_or_default()
        });
        let weak = self.controller.clone();
        ui.on_diff_rows_shown(move |first, visible| {
            with_view(&weak, |view, _| {
                let first = index(first);
                view.diff.show_rows(first..first + index(visible));
            });
        });
    }

    fn restore_layout(&self, controller: &Rc<RepositoryController>) {
        let ui = state_of(controller);
        let state = controller.window_state();
        let size = |key: &str| {
            state
                .splitter_positions
                .get(&format!("{SPLITTER_PREFIX}{key}"))
                .copied()
        };
        let setters: [(&str, &dyn Fn(f32)); 8] = [
            ("list-bottom", &|value| ui.set_list_size_bottom(value)),
            ("list-right", &|value| ui.set_list_size_right(value)),
            ("files-bottom", &|value| ui.set_files_size_bottom(value)),
            ("files-right", &|value| ui.set_files_size_right(value)),
            ("graph", &|value| ui.set_graph_width(value)),
            ("author", &|value| ui.set_author_width(value)),
            ("date", &|value| ui.set_date_width(value)),
            ("commit", &|value| ui.set_commit_width(value)),
        ];
        for (key, set) in setters {
            if let Some(value) = size(key) {
                set(value);
            }
        }
        let split = state.view_choice(SPLIT).unwrap_or_default();
        ui.set_diff_side_by_side(split);
        self.diff.set_layout(DiffLayout::for_split(split));
        ui.set_diff_wrap(state.view_choice(WRAP).unwrap_or_default());
        ui.set_details_right(state.view_choice(DETAILS_RIGHT).unwrap_or_default());
        ui.set_details_visible(state.view_choice(DETAILS).unwrap_or(true));
    }

    fn fit_graph(&self, controller: &Rc<RepositoryController>) {
        let resized = controller
            .window_state()
            .splitter_positions
            .contains_key(&format!("{SPLITTER_PREFIX}graph"));
        if resized {
            return;
        }
        let lanes = self.rows.lane_count().clamp(MIN_LANES, MAX_LANES);
        let ui = state_of(controller);
        ui.set_graph_width(lanes as f32 * ui.get_lane_width());
    }

    fn refs_changed(&self, controller: &Rc<RepositoryController>) {
        let signature = refs_signature(&controller.snapshot());
        let Some(signature) = signature else {
            return;
        };
        let changed = {
            let mut state = self.state.borrow_mut();
            state.refs_signature.replace(signature) != Some(signature)
        };
        if !changed {
            return;
        }
        let weak = self.controller.clone();
        self.reload_timer
            .start(slint::TimerMode::SingleShot, RELOAD_DELAY, move || {
                with_view(&weak, |view, controller| view.reload(controller));
            });
    }

    fn reload(&self, controller: &Rc<RepositoryController>) {
        let keep = self.rows.commit_count();
        self.load_first_page(controller, keep);
    }

    fn restart(&self, controller: &Rc<RepositoryController>) {
        state_of(controller).set_scroll_y(0.0);
        self.update_uncommitted(controller);
        self.load_first_page(controller, 0);
    }

    fn visible(&self, controller: &RepositoryController) -> bool {
        controller.component().get_selected_tab() == WorkspaceTab::History
    }

    fn replace_rows(&self, controller: &Rc<RepositoryController>, commits: Vec<GraphRow>) {
        let first = self.first_visible_commit(controller);
        let before = self.rows.ids();
        self.rows.replace(commits);
        if let Some(shift) = anchor_shift(&before, &self.rows.ids(), first) {
            self.shift_scroll(controller, shift);
        }
    }

    fn first_visible_commit(&self, controller: &Rc<RepositoryController>) -> usize {
        let ui = state_of(controller);
        first_visible(ui.get_scroll_y(), ui.get_row_height()).saturating_sub(self.rows.offset())
    }

    fn shift_scroll(&self, controller: &Rc<RepositoryController>, rows: isize) {
        let ui = state_of(controller);
        let scroll = ui.get_scroll_y();
        let shifted = shifted_scroll(scroll, ui.get_row_height(), rows);
        if shifted != scroll {
            ui.set_scroll_y(shifted);
        }
    }

    fn load_first_page(&self, controller: &Rc<RepositoryController>, keep: usize) {
        if !self.visible(controller) {
            self.stale.set(true);
            return;
        }
        self.stale.set(false);
        let ui = state_of(controller);
        ui.set_loading_more(false);
        let start = {
            let snapshot = controller.snapshot();
            let branches = snapshot.branches.as_deref().unwrap_or_default();
            let tags = snapshot.tags.as_deref().unwrap_or_default();
            let detached = matches!(
                snapshot.info.as_ref().map(|info| &info.head),
                Some(Head::Detached(_))
            );
            self.state.borrow().filter.start(RefSource {
                branches,
                tags,
                detached,
            })
        };
        let (generation, query) = {
            let mut state = self.state.borrow_mut();
            state.generation += 1;
            state.has_more = false;
            let Some(start) = start else {
                state.loading = false;
                drop(state);
                self.rows.replace(Vec::new());
                ui.set_loading(false);
                ui.set_status_text("".into());
                ui.set_empty_title("No commits".into());
                ui.set_empty_message("None of the shown branches has a commit yet.".into());
                return;
            };
            state.loading = true;
            state.start = start.clone();
            (
                state.generation,
                state.filter.query(start, 0, keep.max(PAGE_SIZE)),
            )
        };
        ui.set_loading(true);
        let repository = Arc::clone(controller.repository());
        let weak = self.controller.clone();
        let started = Instant::now();
        controller.spawn(
            move || repository.log(&query),
            move |result| {
                with_view(&weak, |view, controller| {
                    view.first_page_loaded(controller, generation, started, result);
                });
            },
        );
    }

    fn first_page_loaded(
        &self,
        controller: &Rc<RepositoryController>,
        generation: u64,
        started: Instant,
        result: gitrooter_git::Result<LogPage>,
    ) {
        if self.state.borrow().generation != generation {
            return;
        }
        let ui = state_of(controller);
        self.state.borrow_mut().loading = false;
        ui.set_loading(false);
        match result {
            Ok(page) => {
                tracing::info!(
                    rows = page.rows.len(),
                    elapsed_ms = started.elapsed().as_millis(),
                    "history loaded"
                );
                self.state.borrow_mut().has_more = page.has_more;
                self.replace_rows(controller, page.rows);
                let searching = self.state.borrow().filter.is_searching();
                ui.set_empty_title(
                    if searching {
                        "No matching commits"
                    } else {
                        "No commits"
                    }
                    .into(),
                );
                ui.set_empty_message(
                    if searching {
                        "Try another word, an author or the start of a SHA."
                    } else {
                        "There is nothing to show for this branch yet."
                    }
                    .into(),
                );
            }
            Err(error) => {
                tracing::warn!(%error, "could not load history");
                self.rows.replace(Vec::new());
                ui.set_empty_title("History is not available".into());
                ui.set_empty_message(error.to_string().into());
            }
        }
        self.fit_graph(controller);
        self.update_status(controller);
        self.sync_selection(controller);
        self.find_pending(controller);
    }

    fn rows_shown(&self, controller: &Rc<RepositoryController>, end: usize) {
        if end + PREFETCH_ROWS >= self.rows.commit_count() {
            self.load_next_page(controller);
        }
    }

    fn load_next_page(&self, controller: &Rc<RepositoryController>) {
        let (generation, query) = {
            let mut state = self.state.borrow_mut();
            if state.loading || !state.has_more {
                return;
            }
            state.loading = true;
            let loaded = self.rows.commit_count();
            let query = state
                .filter
                .query(state.start.clone(), loaded, page_size(loaded));
            (state.generation, query)
        };
        state_of(controller).set_loading_more(true);
        let repository = Arc::clone(controller.repository());
        let weak = self.controller.clone();
        let started = Instant::now();
        controller.spawn(
            move || repository.log(&query),
            move |result| {
                with_view(&weak, |view, controller| {
                    view.next_page_loaded(controller, generation, started, result);
                });
            },
        );
    }

    fn next_page_loaded(
        &self,
        controller: &Rc<RepositoryController>,
        generation: u64,
        started: Instant,
        result: gitrooter_git::Result<LogPage>,
    ) {
        if self.state.borrow().generation != generation {
            return;
        }
        state_of(controller).set_loading_more(false);
        self.state.borrow_mut().loading = false;
        match result {
            Ok(page) => {
                tracing::info!(
                    skip = self.rows.commit_count(),
                    rows = page.rows.len(),
                    elapsed_ms = started.elapsed().as_millis(),
                    "history page loaded"
                );
                self.state.borrow_mut().has_more = page.has_more;
                self.rows.append(page.rows);
                self.fit_graph(controller);
            }
            Err(error) => {
                tracing::warn!(%error, "could not load more history");
                self.state.borrow_mut().has_more = false;
                controller
                    .toasts()
                    .error("Could not load more history", &error.to_string(), "");
            }
        }
        self.update_status(controller);
        self.find_pending(controller);
    }

    fn update_status(&self, controller: &Rc<RepositoryController>) {
        let state = self.state.borrow();
        let rows = self.rows.commit_count();
        let noun = if state.filter.is_searching() {
            if rows == 1 { "match" } else { "matches" }
        } else if rows == 1 {
            "commit"
        } else {
            "commits"
        };
        let more = if state.has_more { "+" } else { "" };
        let text = if rows == 0 {
            String::new()
        } else {
            format!("{}{more} {noun}", grouped(rows))
        };
        state_of(controller).set_status_text(text.into());
    }

    fn update_uncommitted(&self, controller: &Rc<RepositoryController>) {
        let files = controller
            .snapshot()
            .status
            .as_ref()
            .map_or(0, |status| status.files.len());
        let shown = {
            let state = self.state.borrow();
            !state.filter.is_searching() && !matches!(state.filter.scope, Scope::Branch(_))
        };
        let offset = self.rows.offset();
        if self.rows.set_changed_files(if shown { files } else { 0 }) {
            self.shift_scroll(controller, if offset == 0 { 1 } else { -1 });
            self.sync_selection(controller);
        }
    }

    fn sync_selection(&self, controller: &Rc<RepositoryController>) {
        let selection = self.state.borrow().selection.clone();
        let index = match &selection {
            Some(Selection::Uncommitted) if self.rows.offset() == 1 => Some(0),
            Some(Selection::Commit(id)) => self.rows.index_of(id),
            _ => None,
        };
        state_of(controller).set_selected_index(index.map_or(-1, count));
        if index.is_none() && selection.is_some() {
            self.state.borrow_mut().selection = None;
            self.clear_details(controller);
        } else if let Some(Selection::Commit(id)) = &selection
            && let Some(index) = index
        {
            let stale = self
                .state
                .borrow()
                .details
                .as_ref()
                .is_some_and(|details| details.id == *id);
            if stale && let Some(row) = self.rows.commit(index) {
                let details = self.state.borrow().details.clone();
                if let Some(details) = details {
                    state_of(controller).set_details(commit_view(
                        &details,
                        Some(&row),
                        self.rows.show_remotes(),
                    ));
                }
            }
        }
    }

    fn select_row(&self, controller: &Rc<RepositoryController>, index: i32) {
        let Ok(position) = usize::try_from(index) else {
            return;
        };
        self.state.borrow_mut().pending = None;
        let ui = state_of(controller);
        if self.rows.is_uncommitted(position) {
            ui.set_selected_index(index);
            self.state.borrow_mut().selection = Some(Selection::Uncommitted);
            self.details_timer.stop();
            self.clear_details(controller);
            return;
        }
        let Some(row) = self.rows.commit(position) else {
            return;
        };
        ui.set_selected_index(index);
        let id = row.commit.id;
        let selection = Some(Selection::Commit(id.clone()));
        if self.state.borrow().selection == selection {
            return;
        }
        self.state.borrow_mut().selection = selection;
        let weak = self.controller.clone();
        self.details_timer
            .start(slint::TimerMode::SingleShot, DETAILS_DELAY, move || {
                with_view(&weak, |view, controller| {
                    view.load_details(controller, id.clone())
                });
            });
    }

    fn select_commit(&self, controller: &Rc<RepositoryController>, index: usize) {
        self.select_row(controller, count(index));
        self.reveal.set(self.reveal.get().wrapping_add(1));
        state_of(controller).set_reveal_serial(self.reveal.get());
    }

    pub fn show_commit(&self, controller: &Rc<RepositoryController>, id: CommitId) {
        if let Some(index) = self.rows.index_of(&id) {
            self.state.borrow_mut().pending = None;
            self.select_commit(controller, index);
            return;
        }
        let (filtered, waiting) = {
            let mut state = self.state.borrow_mut();
            state.pending = Some(id);
            let filtered = state.filter.is_searching() || state.filter.scope != Scope::All;
            if filtered {
                state.filter.search.clear();
                state.filter.scope = Scope::All;
            }
            (filtered, state.loading || state.generation == 0)
        };
        if filtered {
            let ui = state_of(controller);
            ui.set_search("".into());
            ui.set_scope_index(0);
            self.restart(controller);
        } else if !waiting {
            self.find_pending(controller);
        }
    }

    fn parent_clicked(&self, controller: &Rc<RepositoryController>, id: &str) {
        let Ok(id) = id.parse::<CommitId>() else {
            return;
        };
        if let Some(index) = self.rows.index_of(&id) {
            self.select_commit(controller, index);
            return;
        }
        self.state.borrow_mut().pending = Some(id);
        self.load_next_page(controller);
    }

    fn find_pending(&self, controller: &Rc<RepositoryController>) {
        let Some(id) = self.state.borrow().pending.clone() else {
            return;
        };
        if let Some(index) = self.rows.index_of(&id) {
            self.state.borrow_mut().pending = None;
            self.select_commit(controller, index);
        } else if self.state.borrow().has_more {
            self.load_next_page(controller);
        } else {
            self.state.borrow_mut().pending = None;
            controller.toasts().info(
                "Commit not shown",
                &format!(
                    "{} is not part of the history shown with these filters.",
                    id.short()
                ),
            );
        }
    }

    fn load_details(&self, controller: &Rc<RepositoryController>, id: CommitId) {
        let generation = {
            let mut state = self.state.borrow_mut();
            state.details_generation += 1;
            state.details_generation
        };
        state_of(controller).set_details_loading(true);
        let repository = Arc::clone(controller.repository());
        let weak = self.controller.clone();
        controller.spawn(
            move || repository.commit_details(&id),
            move |result| {
                with_view(&weak, |view, controller| {
                    view.details_loaded(controller, generation, result);
                });
            },
        );
    }

    fn details_loaded(
        &self,
        controller: &Rc<RepositoryController>,
        generation: u64,
        result: gitrooter_git::Result<CommitDetails>,
    ) {
        if self.state.borrow().details_generation != generation {
            return;
        }
        let ui = state_of(controller);
        ui.set_details_loading(false);
        let details = match result {
            Ok(details) => details,
            Err(error) => {
                tracing::warn!(%error, "could not load commit details");
                self.clear_details(controller);
                controller
                    .toasts()
                    .error("Could not load the commit", &error.to_string(), "");
                return;
            }
        };
        let row = self
            .rows
            .index_of(&details.id)
            .and_then(|index| self.rows.commit(index));
        ui.set_details(commit_view(
            &details,
            row.as_ref(),
            self.rows.show_remotes(),
        ));
        let files: Vec<DiffViewFile> = details.files.iter().map(file_view).collect();
        let has_files = !files.is_empty();
        ui.set_files(ModelRc::new(VecModel::from(files)));
        ui.set_has_details(true);
        {
            let mut state = self.state.borrow_mut();
            state.details = Some(details);
            state.file = None;
        }
        if has_files {
            self.select_file(controller, 0);
        } else {
            ui.set_selected_file(-1);
            self.show_no_diff(
                controller,
                "No file changes",
                "This commit does not change any file.",
            );
        }
    }

    fn clear_details(&self, controller: &Rc<RepositoryController>) {
        let ui = state_of(controller);
        {
            let mut state = self.state.borrow_mut();
            state.details_generation += 1;
            state.diff_generation += 1;
            state.details = None;
            state.file = None;
        }
        ui.set_has_details(false);
        ui.set_details_loading(false);
        ui.set_files(ModelRc::default());
        ui.set_selected_file(-1);
        self.show_no_diff(controller, "No file selected", "");
    }

    fn select_file(&self, controller: &Rc<RepositoryController>, file: i32) {
        let Ok(file) = usize::try_from(file) else {
            return;
        };
        self.state.borrow_mut().file = Some(file);
        state_of(controller).set_selected_file(count(file));
        self.reload_diff(controller);
    }

    fn reload_diff(&self, controller: &Rc<RepositoryController>) {
        let ui = state_of(controller);
        let (generation, request) = {
            let mut state = self.state.borrow_mut();
            let Some(details) = &state.details else {
                return;
            };
            let Some(file) = state.file.and_then(|file| details.files.get(file)) else {
                return;
            };
            let request = DiffRequest {
                target: DiffTarget::Commit(details.id.clone()),
                path: Some(file.path.clone()),
                context_lines: usize::try_from(ui.get_diff_context_lines()).unwrap_or(3),
                ignore_whitespace: ui.get_diff_ignore_whitespace(),
            };
            state.diff_generation += 1;
            (state.diff_generation, request)
        };
        ui.set_diff_loading(true);
        let repository = Arc::clone(controller.repository());
        let weak = self.controller.clone();
        controller.spawn(
            move || repository.diff(&request),
            move |result| {
                with_view(&weak, |view, controller| {
                    view.diff_loaded(controller, generation, result);
                });
            },
        );
    }

    fn diff_loaded(
        &self,
        controller: &Rc<RepositoryController>,
        generation: u64,
        result: gitrooter_git::Result<Diff>,
    ) {
        if self.state.borrow().diff_generation != generation {
            return;
        }
        let ui = state_of(controller);
        ui.set_diff_loading(false);
        ui.set_diff_selected_lines(0);
        match result {
            Ok(diff) => {
                self.diff.set_diff(diff);
                let summary = self.diff.summary();
                ui.set_diff_additions(count(summary.additions));
                ui.set_diff_deletions(count(summary.deletions));
                ui.set_diff_max_columns(count(summary.max_columns));
                ui.set_diff_gutter_digits(count(summary.gutter_digits));
                ui.set_diff_empty_title("No changes".into());
                ui.set_diff_empty_message("Git reports no text changes for this file.".into());
            }
            Err(error) => {
                tracing::warn!(%error, "could not load the commit diff");
                self.show_no_diff(controller, "Diff not available", &error.to_string());
            }
        }
    }

    fn show_no_diff(&self, controller: &Rc<RepositoryController>, title: &str, message: &str) {
        let ui = state_of(controller);
        self.diff.clear();
        ui.set_diff_loading(false);
        ui.set_diff_selected_lines(0);
        ui.set_diff_additions(0);
        ui.set_diff_deletions(0);
        ui.set_diff_empty_title(title.into());
        ui.set_diff_empty_message(message.into());
    }

    fn open_file(&self, controller: &Rc<RepositoryController>, file: usize) {
        let Some(path) = self.diff.file_path(file) else {
            return;
        };
        let path = controller.work_dir().join(path);
        if !path.exists() {
            controller.toasts().info(
                "File not found",
                "The file no longer exists in the working copy.",
            );
            return;
        }
        if let Err(error) = open_folder(&path) {
            controller
                .toasts()
                .error("Could not open the file", &error.to_string(), "");
        }
    }

    fn scope_selected(&self, controller: &Rc<RepositoryController>, name: &str) {
        let index = {
            let mut state = self.state.borrow_mut();
            state.filter.scope = scope_named(name);
            state.pending = None;
            scope_index(&state.filter.scope, &state.branch_names)
        };
        state_of(controller).set_scope_index(count(index.unwrap_or_default()));
        self.restart(controller);
    }

    fn show_scope_matches(&self, controller: &Rc<RepositoryController>) {
        let ui = state_of(controller);
        let items: Vec<slint::SharedString> =
            matching_scopes(&self.state.borrow().branch_names, &ui.get_scope_filter())
                .into_iter()
                .map(Into::into)
                .collect();
        ui.set_scope_matches(ModelRc::new(VecModel::from(items)));
    }

    fn search_edited(&self, controller: &Rc<RepositoryController>) {
        self.state.borrow_mut().pending = None;
        let weak = Rc::downgrade(controller);
        self.search_timer
            .start(slint::TimerMode::SingleShot, SEARCH_DELAY, move || {
                let Some(controller) = weak.upgrade() else {
                    return;
                };
                let search = state_of(&controller).get_search().to_string();
                let view = &controller.history;
                if view.state.borrow().filter.search == search {
                    return;
                }
                view.state.borrow_mut().filter.search = search;
                view.restart(&controller);
            });
    }

    fn remotes_toggled(&self, controller: &Rc<RepositoryController>, show: bool) {
        {
            let mut state = self.state.borrow_mut();
            state.filter.show_remotes = show;
            state.pending = None;
        }
        self.rows.set_show_remotes(show);
        self.restart(controller);
    }

    fn details_toggled(&self, controller: &Rc<RepositoryController>, visible: bool) {
        controller.save_view_choice(DETAILS, visible);
        if !visible {
            return;
        }
        let selection = self.state.borrow().selection.clone();
        let loaded = self
            .state
            .borrow()
            .details
            .as_ref()
            .map(|details| details.id.clone());
        if let Some(Selection::Commit(id)) = selection
            && loaded.as_ref() != Some(&id)
        {
            self.load_details(controller, id);
        }
    }

    fn branches_reloaded(&self, controller: &Rc<RepositoryController>) {
        let names = local_branch_names(
            controller
                .snapshot()
                .branches
                .as_deref()
                .unwrap_or_default(),
        );
        let ui = state_of(controller);
        let (index, scope_lost) = {
            let mut state = self.state.borrow_mut();
            let index = scope_index(&state.filter.scope, &names);
            state.branch_names = names.clone();
            if index.is_none() {
                state.filter.scope = Scope::All;
            }
            (index.unwrap_or_default(), index.is_none())
        };
        let items: Vec<slint::SharedString> =
            scope_items(&names).into_iter().map(Into::into).collect();
        ui.set_scope_items(ModelRc::new(VecModel::from(items)));
        ui.set_scope_index(count(index));
        self.show_scope_matches(controller);
        if scope_lost {
            self.restart(controller);
        }
    }

    fn head_reloaded(&self, controller: &Rc<RepositoryController>) {
        let head = controller
            .snapshot()
            .info
            .as_ref()
            .map(|info| info.head.clone());
        let ui = state_of(controller);
        ui.set_has_branch(matches!(head, Some(Head::Branch(_))));
        ui.set_can_reset(matches!(head, Some(Head::Branch(_) | Head::Detached(_))));
    }
}

impl RepositoryView for HistoryView {
    fn start(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let ui = state_of(&controller);
        let model: Rc<dyn Model<Data = HistoryRow>> = Rc::clone(&self.rows) as _;
        ui.set_rows(ModelRc::from(model));
        ui.set_diff_rows(self.diff.rows());
        ui.set_diff_files(self.diff.files());
        ui.set_loading(true);
        self.rows
            .set_show_remotes(self.state.borrow().filter.show_remotes);
        self.rows.set_scale(GraphScale {
            lane_width: ui.get_lane_width(),
            row_height: ui.get_row_height(),
        });
        let settings = controller.settings();
        ui.set_diff_context_lines(i32::try_from(settings.default_diff_context).unwrap_or(3));
        ui.set_diff_ignore_whitespace(settings.diff_ignore_whitespace);
        self.restore_layout(&controller);
        self.bind(&controller);
    }

    fn on_shown(&self) {
        if let Some(controller) = self.controller.upgrade()
            && self.stale.get()
        {
            self.reload(&controller);
        }
    }

    fn on_reloaded(&self, kind: ReloadKind) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        match kind {
            ReloadKind::Branches => {
                self.branches_reloaded(&controller);
                self.refs_changed(&controller);
            }
            ReloadKind::Info => {
                self.head_reloaded(&controller);
                self.refs_changed(&controller);
            }
            ReloadKind::Tags => self.refs_changed(&controller),
            ReloadKind::Status => self.update_uncommitted(&controller),
            _ => {}
        }
    }
}

fn state_of(controller: &RepositoryController) -> HistoryViewState<'_> {
    controller.component().global::<HistoryViewState>()
}

fn with_view(
    weak: &Weak<RepositoryController>,
    action: impl FnOnce(&HistoryView, &Rc<RepositoryController>),
) {
    if let Some(controller) = weak.upgrade() {
        action(&controller.history, &controller);
    }
}

fn handler<A>(
    weak: &Weak<RepositoryController>,
    action: impl Fn(&HistoryView, &Rc<RepositoryController>, A) + 'static,
) -> impl FnMut(A) + 'static {
    let weak = weak.clone();
    move |argument| {
        if let Some(controller) = weak.upgrade() {
            action(&controller.history, &controller, argument);
        }
    }
}

fn refs_signature(snapshot: &RepositorySnapshot) -> Option<u64> {
    let info = snapshot.info.as_ref()?;
    let branches = snapshot.branches.as_ref()?;
    let tags = snapshot.tags.as_ref()?;
    let mut hasher = DefaultHasher::new();
    match &info.head {
        Head::Branch(name) => ("branch", name.as_str()).hash(&mut hasher),
        Head::Detached(id) => ("detached", id.as_str()).hash(&mut hasher),
        Head::Unborn(name) => ("unborn", name.as_str()).hash(&mut hasher),
    }
    for branch in branches {
        (&branch.full_ref, &branch.target).hash(&mut hasher);
    }
    for tag in tags {
        (&tag.name, &tag.target).hash(&mut hasher);
    }
    Some(hasher.finish())
}

fn page_size(loaded: usize) -> usize {
    PAGE_SIZE.max(loaded / PAGE_GROWTH)
}

fn grouped(value: usize) -> String {
    let digits = value.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (position, digit) in digits.chars().enumerate() {
        if position > 0 && (digits.len() - position).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn index(value: i32) -> usize {
    usize::try_from(value).unwrap_or_default()
}

fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use gitrooter_git::{Branch, Operation, RepositoryInfo};

    use super::*;

    #[test]
    fn pages_grow_with_the_loaded_history() {
        assert_eq!(page_size(0), PAGE_SIZE);
        assert_eq!(page_size(1_500), PAGE_SIZE);
        assert_eq!(page_size(2_000), PAGE_SIZE);
        assert_eq!(page_size(40_000), 10_000);
    }

    #[test]
    fn counts_are_grouped_in_thousands() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1,000");
        assert_eq!(grouped(100_000), "100,000");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }

    #[test]
    fn the_refs_signature_changes_when_a_branch_moves() {
        let mut snapshot = RepositorySnapshot::default();
        assert_eq!(refs_signature(&snapshot), None);
        let target = |digit: char| digit.to_string().repeat(40).parse::<CommitId>().unwrap();
        snapshot.info = Some(RepositoryInfo {
            work_dir: None,
            git_dir: ".git".into(),
            common_dir: ".git".into(),
            is_bare: false,
            is_linked_worktree: false,
            head: Head::Branch("main".to_owned()),
            operation: Operation::None,
        });
        snapshot.tags = Some(Vec::new());
        snapshot.branches = Some(vec![Branch {
            name: "main".to_owned(),
            full_ref: "refs/heads/main".to_owned(),
            is_local: true,
            is_head: true,
            target: target('1'),
            upstream: None,
            ahead: 0,
            behind: 0,
            worktree_path: None,
        }]);
        let first = refs_signature(&snapshot).unwrap();
        assert_eq!(refs_signature(&snapshot), Some(first));
        if let Some(branches) = snapshot.branches.as_mut() {
            branches[0].target = target('2');
        }
        assert_ne!(refs_signature(&snapshot), Some(first));
    }
}
