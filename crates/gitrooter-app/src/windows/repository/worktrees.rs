mod diff_mode;
mod model_sync;
mod rows;
mod summary_queue;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use gitrooter_git::{
    CommitSummary, Diff, Error, Repository, SkippedFile, Worktree, WorktreeDiff, WorktreeSummary,
};
use gitrooter_watch::ChangeSet;
use rfd::AsyncFileDialog;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use uuid::Uuid;

use crate::diff_view::DiffLayout;
use crate::path_display::folder_name;
use crate::relative_time::{now_seconds, relative_time_short};
use crate::windows::WindowController;
use crate::windows::repository::system_open::{open_folder, open_terminal};
use crate::windows::repository::watching::canonical;
use crate::windows::repository::{
    Confirmation, ReloadKind, RepositoryController, RepositoryView, failure_notice,
};
use crate::{
    MissingWorktreeItem, WorkspaceTab, WorktreeCommitItem, WorktreeListItem, WorktreesViewState,
};

use diff_mode::{
    DiffMode, branch_choices, filter_choices, resolve_base, save_base, save_mode, saved_choice,
};
use model_sync::sync_model;
use rows::{
    RowContext, SortOrder, WorktreeEntry, any_moved, can_prune, list_item, missing_entries,
    missing_item, visible_entries,
};
use summary_queue::{SUMMARY_CONCURRENCY, SummaryQueue};

const PULSE_DURATION: Duration = Duration::from_millis(900);
const ACTIVITY_REFRESH: Duration = Duration::from_secs(15);
const COMMIT_LIMIT: usize = 200;
const SKIPPED_NAMES: usize = 3;
const SPLIT: &str = "worktrees-split";
const WRAP: &str = "worktrees-wrap";
const LIST_SPLITTER: &str = "worktrees";
const DEFAULT_LIST_WIDTH: f32 = 380.0;
const DEFAULT_PATH_CHARS: usize = 48;
const FNV_OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
const FNV_PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

pub struct WorktreesView {
    state: Rc<WorktreesState>,
}

impl WorktreesView {
    pub fn new(controller: Weak<RepositoryController>) -> WorktreesView {
        WorktreesView {
            state: Rc::new_cyclic(|this| WorktreesState::new(controller, this.clone())),
        }
    }

    pub fn reveal(&self, path: &Path) {
        self.state.reveal(canonical(path));
    }
}

impl RepositoryView for WorktreesView {
    fn start(&self) {
        self.state.start();
    }

    fn on_shown(&self) {
        self.state.shown();
    }

    fn on_reloaded(&self, kind: ReloadKind) {
        match kind {
            ReloadKind::Worktrees => self.state.worktrees_reloaded(),
            ReloadKind::Branches => self.state.branches_reloaded(),
            _ => {}
        }
    }

    fn on_change(&self, changes: &ChangeSet) {
        self.state.changed(changes);
    }
}

#[derive(Debug, Default)]
struct Load {
    running: bool,
    again: bool,
    stale: bool,
    generation: u64,
}

struct DiffRequest {
    generation: u64,
    path: PathBuf,
    mode: DiffMode,
    base: String,
}

struct WorktreesState {
    controller: Weak<RepositoryController>,
    this: Weak<WorktreesState>,
    entries: RefCell<Vec<WorktreeEntry>>,
    queue: RefCell<SummaryQueue<PathBuf>>,
    sort: Cell<SortOrder>,
    filter: RefCell<String>,
    path_chars: Cell<usize>,
    selected: RefCell<Option<PathBuf>>,
    revealing: RefCell<Option<PathBuf>>,
    mode: Cell<DiffMode>,
    saved_base: RefCell<Option<String>>,
    default_base: RefCell<Option<String>>,
    base_ready: Cell<bool>,
    base: RefCell<String>,
    choices: RefCell<Option<Vec<String>>>,
    branch_filter: RefCell<String>,
    rows: Rc<VecModel<WorktreeListItem>>,
    missing: Rc<VecModel<MissingWorktreeItem>>,
    commits: Rc<VecModel<WorktreeCommitItem>>,
    branches: Rc<VecModel<SharedString>>,
    diff: Rc<crate::diff_view::DiffViewController>,
    diff_load: RefCell<Load>,
    shown_diff: RefCell<Option<Arc<Diff>>>,
    diff_ready: Cell<bool>,
    diff_current: Cell<bool>,
    diff_outdated: Cell<bool>,
    urgent: RefCell<HashSet<PathBuf>>,
    refs_changed: Cell<bool>,
    commits_load: RefCell<Load>,
    pulsing: RefCell<HashMap<PathBuf, Instant>>,
    pulse_timer: Timer,
    activity_timer: Timer,
}

impl WorktreesState {
    fn new(controller: Weak<RepositoryController>, this: Weak<WorktreesState>) -> WorktreesState {
        WorktreesState {
            controller,
            this,
            entries: RefCell::new(Vec::new()),
            queue: RefCell::new(SummaryQueue::new(SUMMARY_CONCURRENCY)),
            sort: Cell::new(SortOrder::default()),
            filter: RefCell::new(String::new()),
            path_chars: Cell::new(DEFAULT_PATH_CHARS),
            selected: RefCell::new(None),
            revealing: RefCell::new(None),
            mode: Cell::new(DiffMode::default()),
            saved_base: RefCell::new(None),
            default_base: RefCell::new(None),
            base_ready: Cell::new(false),
            base: RefCell::new(String::new()),
            choices: RefCell::new(None),
            branch_filter: RefCell::new(String::new()),
            rows: Rc::new(VecModel::default()),
            missing: Rc::new(VecModel::default()),
            commits: Rc::new(VecModel::default()),
            branches: Rc::new(VecModel::default()),
            diff: crate::diff_view::DiffViewController::new(),
            diff_load: RefCell::new(Load::default()),
            shown_diff: RefCell::new(None),
            diff_ready: Cell::new(false),
            diff_current: Cell::new(false),
            diff_outdated: Cell::new(false),
            urgent: RefCell::new(HashSet::new()),
            refs_changed: Cell::new(false),
            commits_load: RefCell::new(Load::default()),
            pulsing: RefCell::new(HashMap::new()),
            pulse_timer: Timer::default(),
            activity_timer: Timer::default(),
        }
    }

    fn ui(&self, apply: impl FnOnce(&WorktreesViewState)) {
        if let Some(controller) = self.controller.upgrade() {
            apply(&controller.component().global::<WorktreesViewState>());
        }
    }

    fn visible(&self) -> bool {
        self.controller.upgrade().is_some_and(|controller| {
            controller.component().get_selected_tab() == WorkspaceTab::Worktrees
        })
    }

    fn repository(&self) -> Option<Arc<Repository>> {
        Some(Arc::clone(self.controller.upgrade()?.repository()))
    }

    fn start(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let window_state = controller.window_state();
        let (mode, saved_base) = saved_choice(&window_state);
        self.mode.set(mode);
        *self.saved_base.borrow_mut() = saved_base;
        let split = window_state.view_choice(SPLIT).unwrap_or_default();
        let wrap = window_state.view_choice(WRAP).unwrap_or_default();
        self.diff.set_layout(DiffLayout::for_split(split));
        let list_width = window_state
            .splitter_positions
            .get(LIST_SPLITTER)
            .copied()
            .unwrap_or(DEFAULT_LIST_WIDTH);
        self.ui(|ui| {
            ui.set_rows(ModelRc::from(Rc::clone(&self.rows)));
            ui.set_missing(ModelRc::from(Rc::clone(&self.missing)));
            ui.set_commits(ModelRc::from(Rc::clone(&self.commits)));
            ui.set_branch_choices(ModelRc::from(Rc::clone(&self.branches)));
            ui.set_diff_rows(self.diff.rows());
            ui.set_diff_files(self.diff.files());
            ui.set_diff_mode(mode.index());
            ui.set_list_width(list_width);
            ui.set_diff_side_by_side(split);
            ui.set_diff_wrap(wrap);
        });
        self.bind();
        self.resolve_default_base();
        let weak = self.this.clone();
        self.activity_timer
            .start(TimerMode::Repeated, ACTIVITY_REFRESH, move || {
                if let Some(state) = weak.upgrade()
                    && state.visible()
                {
                    state.refresh_rows();
                    state.find_moved_worktrees();
                    if state.diff_outdated.get() {
                        state.request_diff(false);
                    }
                }
            });
        self.branches_reloaded();
        self.worktrees_reloaded();
    }

    fn resolve_default_base(&self) {
        let (Some(controller), Some(repository)) = (self.controller.upgrade(), self.repository())
        else {
            return;
        };
        let weak = self.this.clone();
        controller.spawn(
            move || repository.default_branch(),
            move |result| {
                let Some(state) = weak.upgrade() else {
                    return;
                };
                match result {
                    Ok(default) => *state.default_base.borrow_mut() = default,
                    Err(error) => tracing::warn!(%error, "could not resolve the default branch"),
                }
                state.base_ready.set(true);
                state.update_base();
                state.request_all_summaries();
                state.request_diff(true);
            },
        );
    }

    fn update_base(&self) -> bool {
        let base = resolve_base(
            self.saved_base.borrow().as_deref(),
            self.default_base.borrow().as_deref(),
            self.choices.borrow().as_deref(),
        );
        let changed = *self.base.borrow() != base;
        if changed {
            self.ui(|ui| ui.set_base_branch(base.as_str().into()));
            *self.base.borrow_mut() = base;
        }
        changed
    }

    fn find_moved_worktrees(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let folders: Vec<PathBuf> = self
            .entries
            .borrow()
            .iter()
            .filter(|entry| !entry.is_missing() && !entry.worktree.is_bare)
            .map(|entry| entry.worktree.path.clone())
            .collect();
        let weak = self.controller.clone();
        controller.spawn(
            move || any_moved(&folders),
            move |moved| {
                if let (true, Some(controller)) = (moved, weak.upgrade()) {
                    controller.reload(ReloadKind::Worktrees);
                }
            },
        );
    }

    fn shown(&self) {
        self.refresh_rows();
        self.find_moved_worktrees();
        self.pump();
        let stale = std::mem::take(&mut self.diff_load.borrow_mut().stale);
        if stale {
            self.request_diff(false);
        }
        let stale = std::mem::take(&mut self.commits_load.borrow_mut().stale);
        if stale {
            self.request_commits(false);
        }
    }

    fn worktrees_reloaded(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let Some(worktrees) = controller.snapshot().worktrees.clone() else {
            return;
        };
        let previous_head = self.selected_entry().map(|entry| entry.worktree.head);
        let entries = merge_entries(&self.entries.borrow(), worktrees);
        let keys: HashSet<PathBuf> = entries.iter().map(|entry| entry.key.clone()).collect();
        self.queue.borrow_mut().retain(|key| keys.contains(key));
        self.pulsing
            .borrow_mut()
            .retain(|key, _| keys.contains(key));
        *self.entries.borrow_mut() = entries;
        self.ui(|ui| ui.set_loading(false));
        let revealed = self.take_revealed();
        let selection_changed = self.ensure_selection() || revealed;
        self.refresh_rows();
        self.refresh_detail();
        self.request_all_summaries();
        let head = self.selected_entry().map(|entry| entry.worktree.head);
        let refs_changed = self.refs_changed.replace(false);
        if selection_changed {
            self.selection_changed();
        } else if refs_changed || head != previous_head {
            self.request_diff(false);
            self.request_commits(false);
        }
    }

    fn branches_reloaded(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let Some(branches) = controller
            .snapshot()
            .branches
            .as_deref()
            .map(branch_choices)
        else {
            return;
        };
        *self.choices.borrow_mut() = Some(branches);
        self.refresh_branch_choices();
        if self.base_ready.get() && self.update_base() {
            self.base_changed();
        }
    }

    fn base_changed(&self) {
        self.request_all_summaries();
        if self.mode.get() == DiffMode::Against {
            self.request_diff(true);
        }
        self.request_commits(true);
    }

    fn refresh_branch_choices(&self) {
        let choices = self.choices.borrow();
        let filtered = filter_choices(
            choices.as_deref().unwrap_or_default(),
            &self.branch_filter.borrow(),
        );
        let items: Vec<SharedString> = filtered.into_iter().map(SharedString::from).collect();
        sync_model(&self.branches, items);
    }

    fn selected_entry(&self) -> Option<WorktreeEntry> {
        let selected = self.selected.borrow();
        let key = selected.as_ref()?;
        self.entries
            .borrow()
            .iter()
            .find(|entry| &entry.key == key)
            .cloned()
    }

    fn ensure_selection(&self) -> bool {
        if self
            .selected_entry()
            .is_some_and(|entry| !entry.is_missing())
        {
            return false;
        }
        let entries = self.entries.borrow();
        let next = entries
            .iter()
            .find(|entry| entry.worktree.is_current && !entry.is_missing())
            .or_else(|| {
                visible_entries(&entries, self.sort.get(), "", now_seconds())
                    .first()
                    .copied()
            })
            .map(|entry| entry.key.clone());
        drop(entries);
        let changed = *self.selected.borrow() != next;
        *self.selected.borrow_mut() = next;
        changed
    }

    fn select(&self, id: &str) {
        let key = self
            .entries
            .borrow()
            .iter()
            .find(|entry| entry.worktree.path.display().to_string() == id && !entry.is_missing())
            .map(|entry| entry.key.clone());
        if key.is_none() || *self.selected.borrow() == key {
            return;
        }
        *self.selected.borrow_mut() = key;
        self.refresh_rows();
        self.selection_changed();
    }

    fn reveal(&self, key: PathBuf) {
        *self.filter.borrow_mut() = String::new();
        self.ui(|ui| ui.set_filter(SharedString::new()));
        *self.revealing.borrow_mut() = Some(key);
        let revealed = self.take_revealed();
        self.refresh_rows();
        if revealed {
            self.selection_changed();
        }
    }

    fn take_revealed(&self) -> bool {
        let Some(key) = self.revealing.borrow().clone() else {
            return false;
        };
        let found = self
            .entries
            .borrow()
            .iter()
            .any(|entry| entry.key == key && !entry.is_missing());
        if !found {
            return false;
        }
        *self.revealing.borrow_mut() = None;
        let changed = self.selected.borrow().as_ref() != Some(&key);
        *self.selected.borrow_mut() = Some(key);
        changed
    }

    fn selection_changed(&self) {
        self.diff.clear();
        self.diff_ready.set(false);
        self.commits.set_vec(Vec::new());
        self.ui(|ui| {
            ui.set_diff_scroll_x(0.0);
            ui.set_diff_scroll_y(0.0);
            ui.set_diff_selected_lines(0);
            ui.set_diff_error("".into());
            ui.set_diff_notice("".into());
        });
        self.refresh_detail();
        self.request_diff(true);
        self.request_commits(true);
    }

    fn refresh_rows(&self) {
        let entries = self.entries.borrow();
        let pulsing: HashSet<PathBuf> = self.pulsing.borrow().keys().cloned().collect();
        let now = now_seconds();
        let context = RowContext {
            now,
            path_chars: self.path_chars.get(),
            pulsing: &pulsing,
        };
        let filter = self.filter.borrow();
        let rows: Vec<WorktreeListItem> = visible_entries(&entries, self.sort.get(), &filter, now)
            .into_iter()
            .map(|entry| list_item(entry, &context))
            .collect();
        let missing: Vec<MissingWorktreeItem> = missing_entries(&entries, &filter)
            .into_iter()
            .map(|entry| missing_item(entry, &context))
            .collect();
        let total = entries.iter().filter(|entry| !entry.is_missing()).count();
        let selected_id = self
            .selected
            .borrow()
            .as_ref()
            .and_then(|key| entries.iter().find(|entry| &entry.key == key))
            .map(|entry| entry.worktree.path.display().to_string())
            .unwrap_or_default();
        drop(entries);
        drop(filter);
        sync_model(&self.rows, rows);
        sync_model(&self.missing, missing);
        self.ui(|ui| {
            ui.set_total(count(total));
            ui.set_selected_id(selected_id.into());
        });
    }

    fn reveal_selected(&self) {
        self.ui(|ui| {
            let selected = ui.get_selected_id();
            if let Some(position) = self.rows.iter().position(|row| row.id == selected) {
                ui.set_reveal_index(count(position));
                ui.set_reveal_serial(ui.get_reveal_serial().wrapping_add(1));
            }
        });
    }

    fn refresh_detail(&self) {
        let entry = self.selected_entry();
        let summary = self.diff.summary();
        let ready = self.diff_ready.get();
        self.ui(|ui| {
            ui.set_has_selection(entry.is_some());
            let Some(entry) = entry else {
                return;
            };
            ui.set_detail_name(entry.name().into());
            ui.set_detail_branch(
                crate::windows::repository::title::head_label(&entry.worktree.head).into(),
            );
            ui.set_detail_detached(entry.branch_name().is_none());
            ui.set_detail_path(entry.worktree.path.display().to_string().into());
            ui.set_detail_is_current(entry.worktree.is_current);
            ui.set_summary_ready(ready);
            ui.set_changed_files(count(summary.files));
            ui.set_additions(count(summary.additions));
            ui.set_deletions(count(summary.deletions));
            ui.set_commits_ahead(count(
                entry
                    .summary
                    .as_ref()
                    .map_or(0, |summary| summary.base_ahead),
            ));
        });
    }

    fn request_all_summaries(&self) {
        let mut first = self.urgent.take();
        first.extend(self.selected.borrow().clone());
        let keys: Vec<PathBuf> = self
            .entries
            .borrow()
            .iter()
            .filter(|entry| !entry.is_missing())
            .map(|entry| entry.key.clone())
            .collect();
        {
            let mut queue = self.queue.borrow_mut();
            let (first, others): (Vec<PathBuf>, Vec<PathBuf>) =
                keys.into_iter().partition(|key| first.contains(key));
            for key in others {
                queue.request(key);
            }
            for key in first {
                queue.request_first(key);
            }
        }
        self.pump();
    }

    fn pump(&self) {
        if !self.base_ready.get() || !self.visible() {
            return;
        }
        let (Some(controller), Some(repository)) = (self.controller.upgrade(), self.repository())
        else {
            return;
        };
        loop {
            let Some(key) = self.queue.borrow_mut().next() else {
                break;
            };
            let path = self
                .entries
                .borrow()
                .iter()
                .find(|entry| entry.key == key)
                .map(|entry| entry.worktree.path.clone());
            let Some(path) = path else {
                self.queue.borrow_mut().finish(&key);
                continue;
            };
            let base = self.base.borrow().clone();
            let repository = Arc::clone(&repository);
            let weak = self.this.clone();
            controller.spawn(
                move || load_summary(&repository, &path, &base).map(|summary| (summary, base)),
                move |result| {
                    if let Some(state) = weak.upgrade() {
                        state.summary_loaded(key, result);
                    }
                },
            );
        }
    }

    fn summary_loaded(
        &self,
        key: PathBuf,
        result: gitrooter_git::Result<(WorktreeSummary, String)>,
    ) {
        self.queue.borrow_mut().finish(&key);
        let current_base = self.base.borrow().clone();
        let mut failed = false;
        {
            let mut entries = self.entries.borrow_mut();
            if let Some(entry) = entries.iter_mut().find(|entry| entry.key == key) {
                match result {
                    Ok((summary, base)) => {
                        if base == current_base || entry.summary.is_none() {
                            entry.summary = Some(summary);
                            entry.failed = false;
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, path = %key.display(), "could not summarise a worktree");
                        entry.failed = true;
                        failed = true;
                    }
                }
            }
        }
        if failed {
            self.find_moved_worktrees();
        }
        self.refresh_rows();
        if self.selected.borrow().as_ref() == Some(&key) {
            self.refresh_detail();
        }
        self.pump();
    }

    fn request_diff(&self, reset: bool) {
        let mut load = self.diff_load.borrow_mut();
        if reset {
            load.generation += 1;
            self.diff_current.set(false);
        }
        if !self.base_ready.get() || !self.visible() {
            load.stale = true;
            return;
        }
        if load.running {
            load.again = true;
            return;
        }
        drop(load);
        self.start_diff();
    }

    fn start_diff(&self) {
        let (Some(controller), Some(repository), Some(entry)) = (
            self.controller.upgrade(),
            self.repository(),
            self.selected_entry(),
        ) else {
            return;
        };
        let request = {
            let mut load = self.diff_load.borrow_mut();
            load.running = true;
            load.again = false;
            DiffRequest {
                generation: load.generation,
                path: entry.worktree.path.clone(),
                mode: self.mode.get(),
                base: self.base.borrow().clone(),
            }
        };
        if !self.diff_ready.get() {
            self.ui(|ui| ui.set_diff_loading(true));
        }
        let generation = request.generation;
        let weak = self.this.clone();
        controller.spawn(
            move || repository.worktree_diff(&request.path, &request.mode.git_mode(&request.base)),
            move |result| {
                if let Some(state) = weak.upgrade() {
                    state.diff_loaded(generation, result);
                }
            },
        );
    }

    fn diff_loaded(&self, generation: u64, result: gitrooter_git::Result<WorktreeDiff>) {
        let again = {
            let mut load = self.diff_load.borrow_mut();
            load.running = false;
            let again = load.again || load.generation != generation;
            load.again = false;
            again
        };
        if generation == self.diff_load.borrow().generation {
            match result {
                Ok(WorktreeDiff { diff, skipped }) => {
                    let unchanged =
                        self.diff_ready.get() && self.shown_diff.borrow().as_deref() == Some(&diff);
                    if !unchanged {
                        let diff = Arc::new(diff);
                        self.diff.set_diff(Arc::clone(&diff));
                        *self.shown_diff.borrow_mut() = Some(diff);
                    }
                    self.diff_ready.set(true);
                    self.diff_current.set(true);
                    self.diff_outdated.set(false);
                    let summary = self.diff.summary();
                    self.ui(|ui| {
                        ui.set_diff_error("".into());
                        ui.set_diff_notice(skipped_text(&skipped).into());
                        ui.set_diff_loading(false);
                        ui.set_diff_additions(count(summary.additions));
                        ui.set_diff_deletions(count(summary.deletions));
                        ui.set_diff_max_columns(count(summary.max_columns));
                        ui.set_diff_gutter_digits(count(summary.gutter_digits));
                        ui.set_diff_selected_lines(count(self.diff.selected_line_count()));
                    });
                }
                Err(error) => {
                    tracing::warn!(%error, "could not load the worktree diff");
                    self.find_moved_worktrees();
                    let reason = failure_notice("Diff", &error).message;
                    self.diff_outdated.set(true);
                    if self.diff_ready.get() && self.diff_current.get() {
                        self.ui(|ui| {
                            ui.set_diff_loading(false);
                            ui.set_diff_notice(outdated_text(&reason).into());
                        });
                    } else {
                        self.diff.clear();
                        self.diff_ready.set(false);
                        self.ui(|ui| {
                            ui.set_diff_loading(false);
                            ui.set_diff_notice("".into());
                            ui.set_diff_error(reason.into());
                        });
                    }
                }
            }
            self.refresh_detail();
        }
        if again {
            self.request_diff(false);
        }
    }

    fn request_commits(&self, reset: bool) {
        let mut load = self.commits_load.borrow_mut();
        if reset {
            load.generation += 1;
        }
        if self.mode.get() != DiffMode::Against {
            drop(load);
            self.commits.set_vec(Vec::new());
            return;
        }
        if !self.base_ready.get() || !self.visible() {
            load.stale = true;
            return;
        }
        if load.running {
            load.again = true;
            return;
        }
        drop(load);
        self.start_commits();
    }

    fn start_commits(&self) {
        let (Some(controller), Some(repository), Some(entry)) = (
            self.controller.upgrade(),
            self.repository(),
            self.selected_entry(),
        ) else {
            return;
        };
        let generation = {
            let mut load = self.commits_load.borrow_mut();
            load.running = true;
            load.again = false;
            load.generation
        };
        let path = entry.worktree.path.clone();
        let base = self.base.borrow().clone();
        self.ui(|ui| ui.set_commits_loading(true));
        let weak = self.this.clone();
        controller.spawn(
            move || repository.worktree_commits(&path, &base, COMMIT_LIMIT),
            move |result| {
                if let Some(state) = weak.upgrade() {
                    state.commits_loaded(generation, result);
                }
            },
        );
    }

    fn commits_loaded(&self, generation: u64, result: gitrooter_git::Result<Vec<CommitSummary>>) {
        let again = {
            let mut load = self.commits_load.borrow_mut();
            load.running = false;
            let again = load.again || load.generation != generation;
            load.again = false;
            again
        };
        self.ui(|ui| ui.set_commits_loading(false));
        if generation == self.commits_load.borrow().generation {
            match result {
                Ok(commits) => {
                    let now = now_seconds();
                    let items = commits
                        .iter()
                        .map(|commit| commit_item(commit, now))
                        .collect();
                    sync_model(&self.commits, items);
                }
                Err(error) => {
                    tracing::warn!(%error, "could not list the worktree's commits");
                    self.commits.set_vec(Vec::new());
                }
            }
        }
        if again {
            self.request_commits(false);
        }
    }

    fn changed(&self, changes: &ChangeSet) {
        let known: HashSet<PathBuf> = self
            .entries
            .borrow()
            .iter()
            .map(|entry| entry.key.clone())
            .collect();
        let edited: HashSet<PathBuf> = changes
            .files_changed
            .iter()
            .chain(&changes.index_changed)
            .filter(|path| known.contains(*path))
            .cloned()
            .collect();
        let mut touched = edited.clone();
        touched.extend(
            changes
                .operation_changed
                .iter()
                .filter(|path| known.contains(*path))
                .cloned(),
        );
        if changes.refs_changed {
            self.refs_changed.set(true);
            self.urgent.borrow_mut().extend(touched.iter().cloned());
            if !changes.worktrees_changed
                && let Some(controller) = self.controller.upgrade()
            {
                controller.reload(ReloadKind::Worktrees);
            }
        } else if !touched.is_empty() {
            {
                let mut queue = self.queue.borrow_mut();
                for key in &touched {
                    queue.request_first(key.clone());
                }
            }
            self.pump();
        }
        if !edited.is_empty() {
            self.pulse(edited);
        }
        let selected = self.selected.borrow().clone();
        let selected_touched = selected.is_some_and(|key| touched.contains(&key));
        if selected_touched && !changes.refs_changed {
            self.request_diff(false);
            if !changes.operation_changed.is_empty() {
                self.request_commits(false);
            }
        }
    }

    fn pulse(&self, keys: HashSet<PathBuf>) {
        let until = Instant::now() + PULSE_DURATION;
        {
            let mut pulsing = self.pulsing.borrow_mut();
            for key in keys {
                pulsing.insert(key, until);
            }
        }
        self.refresh_rows();
        self.schedule_pulse_end();
    }

    fn schedule_pulse_end(&self) {
        let next = self.pulsing.borrow().values().min().copied();
        let Some(next) = next else {
            self.pulse_timer.stop();
            return;
        };
        let weak = self.this.clone();
        self.pulse_timer.start(
            TimerMode::SingleShot,
            next.saturating_duration_since(Instant::now()),
            move || {
                if let Some(state) = weak.upgrade() {
                    let now = Instant::now();
                    state.pulsing.borrow_mut().retain(|_, until| *until > now);
                    state.refresh_rows();
                    state.schedule_pulse_end();
                }
            },
        );
    }

    fn set_mode(&self, mode: DiffMode) {
        self.ui(|ui| ui.set_diff_mode(mode.index()));
        if self.mode.replace(mode) == mode {
            return;
        }
        if let Some(controller) = self.controller.upgrade() {
            controller.update_window_state(|state| save_mode(state, mode));
        }
        self.diff_ready.set(false);
        self.diff.clear();
        self.ui(|ui| {
            ui.set_diff_scroll_y(0.0);
            ui.set_diff_selected_lines(0);
            ui.set_diff_error("".into());
            ui.set_diff_notice("".into());
        });
        self.refresh_detail();
        self.request_diff(true);
        self.request_commits(true);
    }

    fn set_base(&self, base: &str) {
        *self.saved_base.borrow_mut() = Some(base.to_owned());
        if let Some(controller) = self.controller.upgrade() {
            controller.update_window_state(|state| save_base(state, base));
        }
        if self.update_base() {
            self.base_changed();
        }
    }

    fn selected_path(&self) -> Option<PathBuf> {
        self.selected_entry().map(|entry| entry.worktree.path)
    }

    fn entry_by_id(&self, id: &str) -> Option<WorktreeEntry> {
        self.entries
            .borrow()
            .iter()
            .find(|entry| entry.worktree.path.display().to_string() == id)
            .cloned()
    }

    fn locate(&self, id: &str) {
        let Some(entry) = self.entry_by_id(id) else {
            return;
        };
        let mut dialog = AsyncFileDialog::new().set_title(format!("Locate {}", entry.name()));
        if let Some(parent) = entry.worktree.path.parent().filter(|dir| dir.is_dir()) {
            dialog = dialog.set_directory(parent);
        }
        let weak = self.this.clone();
        let picked = slint::spawn_local(async move {
            let Some(folder) = dialog.pick_folder().await else {
                return;
            };
            let (Some(state), path) = (weak.upgrade(), folder.path().to_path_buf()) else {
                return;
            };
            state.relocate(entry.worktree.path, path);
        });
        if let Err(error) = picked {
            tracing::error!(%error, "could not show the folder picker");
        }
    }

    fn relocate(&self, missing: PathBuf, path: PathBuf) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let name = folder_name(&path);
        controller.run_git_action_then(
            "Locate worktree",
            move |action| action.repository().relocate_worktree(&missing, &path),
            move |controller, result| {
                if result.is_ok() {
                    controller
                        .toasts()
                        .success("Worktree repaired", &format!("{name} is linked again."));
                }
            },
        );
    }

    fn prune_one(&self, id: &str) {
        let (Some(controller), Some(entry)) = (self.controller.upgrade(), self.entry_by_id(id))
        else {
            return;
        };
        if !can_prune(&entry.worktree) {
            return;
        }
        let name = entry.name();
        let path = entry.worktree.path.clone();
        controller.confirm(
            Confirmation {
                title: format!("Prune {name}?"),
                message: format!(
                    "Git's record of the missing worktree at {} will be removed. Its branch is kept.",
                    path.display()
                ),
                confirm_text: "Prune".to_owned(),
                danger: true,
            },
            {
                let weak = self.this.clone();
                move |_| {
                    if let Some(state) = weak.upgrade() {
                        state.prune(vec![path]);
                    }
                }
            },
        );
    }

    fn prune_stale(&self) {
        let (Some(controller), Some(repository)) = (self.controller.upgrade(), self.repository())
        else {
            return;
        };
        self.ui(|ui| ui.set_pruning(true));
        let weak = self.this.clone();
        controller.spawn(
            move || repository.prune_worktrees(true),
            move |result| {
                if let Some(state) = weak.upgrade() {
                    state.ui(|ui| ui.set_pruning(false));
                    state.confirm_prune(result);
                }
            },
        );
    }

    fn confirm_prune(&self, result: gitrooter_git::Result<Vec<Worktree>>) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let stale: Vec<Worktree> = match result {
            Ok(worktrees) => worktrees.into_iter().filter(can_prune).collect(),
            Err(error) => {
                controller.toasts().error(
                    "Could not check for stale worktrees",
                    &error.to_string(),
                    "",
                );
                return;
            }
        };
        if stale.is_empty() {
            controller.toasts().info(
                "Nothing to prune",
                "Every registered worktree folder exists.",
            );
            return;
        }
        let paths: Vec<PathBuf> = stale.iter().map(|worktree| worktree.path.clone()).collect();
        controller.confirm(
            Confirmation {
                title: prune_title(stale.len()),
                message: prune_message(&stale),
                confirm_text: "Prune".to_owned(),
                danger: true,
            },
            {
                let weak = self.this.clone();
                move |_| {
                    if let Some(state) = weak.upgrade() {
                        state.prune(paths);
                    }
                }
            },
        );
    }

    fn prune(&self, paths: Vec<PathBuf>) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        self.ui(|ui| ui.set_pruning(true));
        let weak = self.this.clone();
        controller.run_git_action_then(
            "Prune worktrees",
            move |action| action.repository().prune_worktrees_matching(&paths),
            move |controller, result| {
                if let Some(state) = weak.upgrade() {
                    state.ui(|ui| ui.set_pruning(false));
                }
                match result {
                    Ok(pruned) if pruned.is_empty() => controller.toasts().info(
                        "Nothing was pruned",
                        "The worktrees were found again or are locked.",
                    ),
                    Ok(pruned) => controller.toasts().success(&prune_done(pruned.len()), ""),
                    Err(_) => {}
                }
            },
        );
    }

    fn open_selected(&self, open: fn(&Path) -> std::io::Result<()>, failure: &str) {
        let (Some(controller), Some(path)) = (self.controller.upgrade(), self.selected_path())
        else {
            return;
        };
        if let Err(error) = open(&path) {
            controller.toasts().error(failure, &error.to_string(), "");
        }
    }

    fn open_window(&self) {
        let (Some(controller), Some(path)) = (self.controller.upgrade(), self.selected_path())
        else {
            return;
        };
        let Some(context) = controller.context() else {
            return;
        };
        let main = context
            .registry()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .find_by_path(&path)
            .cloned();
        let opened = match main {
            Some(main) if canonical(&main.path) != canonical(&path) => {
                let mut entry = main;
                entry.id = worktree_window_id(entry.id, &canonical(&path));
                entry.display_name = format!("{} · {}", entry.display_name, folder_name(&path));
                entry.path = path.clone();
                context.open_repository_entry(entry)
            }
            _ => context.open_repository(&path),
        };
        if let Err(error) = opened {
            controller
                .toasts()
                .error("Could not open the worktree", &error.to_string(), "");
        }
    }

    fn bind(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let ui = controller.component().global::<WorktreesViewState>();
        let weak = self.this.clone();
        let with = move |action: &dyn Fn(&WorktreesState)| {
            if let Some(state) = weak.upgrade() {
                action(&state);
            }
        };
        let handler = Rc::new(with);

        let on = Rc::clone(&handler);
        ui.on_row_clicked(move |id| on(&|state| state.select(&id)));
        let on = Rc::clone(&handler);
        ui.on_filter_edited(move |text| {
            on(&|state| {
                *state.filter.borrow_mut() = text.to_string();
                state.refresh_rows();
            });
        });
        let on = Rc::clone(&handler);
        ui.on_sort_selected(move |index| {
            on(&|state| {
                state.sort.set(SortOrder::from_index(index));
                state.refresh_rows();
                state.reveal_selected();
            });
        });
        let on = Rc::clone(&handler);
        ui.on_path_chars_changed(move |chars| {
            on(&|state| {
                let chars = usize::try_from(chars).unwrap_or(DEFAULT_PATH_CHARS);
                if state.path_chars.replace(chars) != chars {
                    state.refresh_rows();
                }
            });
        });
        let on = Rc::clone(&handler);
        ui.on_list_resized(move |width| {
            on(&|state| {
                if let Some(controller) = state.controller.upgrade() {
                    controller.update_window_state(|window| {
                        window
                            .splitter_positions
                            .insert(LIST_SPLITTER.to_owned(), width);
                    });
                }
            });
        });
        let on = Rc::clone(&handler);
        ui.on_locate(move |id| on(&|state| state.locate(&id)));
        let on = Rc::clone(&handler);
        ui.on_prune(move |id| on(&|state| state.prune_one(&id)));
        let on = Rc::clone(&handler);
        ui.on_prune_stale(move || on(&|state| state.prune_stale()));
        let on = Rc::clone(&handler);
        ui.on_open_folder(move || {
            on(&|state| state.open_selected(open_folder, "Could not open the folder"));
        });
        let on = Rc::clone(&handler);
        ui.on_open_terminal(move || {
            on(&|state| state.open_selected(open_terminal, "Could not open a terminal"));
        });
        let on = Rc::clone(&handler);
        ui.on_open_window(move || on(&|state| state.open_window()));
        let on = Rc::clone(&handler);
        ui.on_path_copied(move || {
            on(&|state| {
                if let Some(controller) = state.controller.upgrade() {
                    controller.toasts().info("Path copied", "");
                }
            });
        });
        let on = Rc::clone(&handler);
        ui.on_diff_mode_selected(move |mode| {
            on(&|state| state.set_mode(DiffMode::from_index(mode)))
        });
        let on = Rc::clone(&handler);
        ui.on_base_selected(move |branch| on(&|state| state.set_base(&branch)));
        let on = Rc::clone(&handler);
        ui.on_branch_filter_edited(move |text| {
            on(&|state| {
                *state.branch_filter.borrow_mut() = text.to_string();
                state.refresh_branch_choices();
            });
        });
        self.bind_diff(&ui);
    }

    fn bind_diff(&self, ui: &WorktreesViewState) {
        let diff = Rc::clone(&self.diff);
        let saved = self.controller.clone();
        ui.on_diff_layout_toggled(move |side_by_side| {
            diff.set_layout(DiffLayout::for_split(side_by_side));
            if let Some(controller) = saved.upgrade() {
                controller.save_view_choice(SPLIT, side_by_side);
            }
        });
        let saved = self.controller.clone();
        ui.on_diff_wrap_toggled(move |wrap| {
            if let Some(controller) = saved.upgrade() {
                controller.save_view_choice(WRAP, wrap);
            }
        });
        let diff = Rc::clone(&self.diff);
        ui.on_diff_file_toggled(move |file| diff.toggle_file(index(file)));
        let diff = Rc::clone(&self.diff);
        ui.on_diff_all_files_toggled(move |collapsed| diff.set_all_collapsed(collapsed));
        let diff = Rc::clone(&self.diff);
        let weak = self.this.clone();
        ui.on_diff_gutter_pressed(move |row, side, extend| {
            diff.press(index(row), side, extend);
            if let Some(state) = weak.upgrade() {
                state.show_selected_lines();
            }
        });
        let diff = Rc::clone(&self.diff);
        let weak = self.this.clone();
        ui.on_diff_gutter_dragged(move |row, side| {
            diff.drag(index(row), side);
            if let Some(state) = weak.upgrade() {
                state.show_selected_lines();
            }
        });
        let diff = Rc::clone(&self.diff);
        let weak = self.this.clone();
        ui.on_diff_selection_cleared(move || {
            diff.clear_selection();
            if let Some(state) = weak.upgrade() {
                state.show_selected_lines();
            }
        });
        let diff = Rc::clone(&self.diff);
        ui.on_diff_copy_selection(move || diff.selected_text().into());
        let diff = Rc::clone(&self.diff);
        ui.on_diff_rows_shown(move |first, visible| {
            let first = index(first);
            diff.show_rows(first..first + index(visible));
        });
    }

    fn show_selected_lines(&self) {
        let lines = count(self.diff.selected_line_count());
        self.ui(|ui| ui.set_diff_selected_lines(lines));
    }
}

fn merge_entries(previous: &[WorktreeEntry], worktrees: Vec<Worktree>) -> Vec<WorktreeEntry> {
    worktrees
        .into_iter()
        .map(|worktree| {
            let key = canonical(&worktree.path);
            let mut entry = WorktreeEntry::new(key, worktree);
            if let Some(old) = previous.iter().find(|old| old.key == entry.key) {
                entry.summary = old.summary.clone();
                entry.failed = old.failed;
            }
            entry
        })
        .collect()
}

fn load_summary(
    repository: &Repository,
    path: &Path,
    base: &str,
) -> gitrooter_git::Result<WorktreeSummary> {
    match repository.worktree_summary(path, Some(base)) {
        Err(Error::InvalidRevision { .. }) => repository.worktree_summary(path, None),
        result => result,
    }
}

fn commit_item(commit: &CommitSummary, now: i64) -> WorktreeCommitItem {
    WorktreeCommitItem {
        short_id: commit.short_id.as_str().into(),
        subject: commit.subject.as_str().into(),
        author: commit.author_name.as_str().into(),
        when: relative_time_short(now, commit.author_time.seconds).into(),
    }
}

fn skipped_text(skipped: &[SkippedFile]) -> String {
    match skipped {
        [] => String::new(),
        [only] => format!("{} is not shown: {}.", only.path, only.reason),
        [first, ..] => {
            let names: Vec<&str> = skipped
                .iter()
                .take(SKIPPED_NAMES)
                .map(|file| file.path.as_str())
                .collect();
            let more = if skipped.len() > SKIPPED_NAMES {
                ", …"
            } else {
                ""
            };
            format!(
                "{} untracked items are not shown ({}{more}): {}.",
                skipped.len(),
                names.join(", "),
                first.reason
            )
        }
    }
}

fn outdated_text(reason: &str) -> String {
    format!("This diff may be out of date, the last refresh failed: {reason}")
}

fn prune_title(count: usize) -> String {
    match count {
        1 => "Prune 1 stale worktree?".to_owned(),
        count => format!("Prune {count} stale worktrees?"),
    }
}

fn prune_message(stale: &[Worktree]) -> String {
    let list: Vec<String> = stale
        .iter()
        .map(|worktree| format!("• {}", worktree.path.display()))
        .collect();
    let intro = if stale.len() == 1 {
        "Git's record of this missing worktree will be removed. Its branch is kept."
    } else {
        "Git's records of these missing worktrees will be removed. Their branches are kept."
    };
    format!("{intro}\n\n{}", list.join("\n"))
}

fn prune_done(count: usize) -> String {
    match count {
        1 => "Pruned 1 worktree".to_owned(),
        count => format!("Pruned {count} worktrees"),
    }
}

fn worktree_window_id(repository: Uuid, path: &Path) -> Uuid {
    let mut hash = FNV_OFFSET;
    for byte in path.to_string_lossy().to_lowercase().bytes() {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    Uuid::from_u128(repository.as_u128() ^ hash)
}

fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn index(value: i32) -> usize {
    usize::try_from(value).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use gitrooter_git::{CommitId, Head, Timestamp, WorktreeState};

    use super::*;

    #[test]
    fn worktree_windows_get_a_stable_id_of_their_own() {
        let repository = Uuid::from_u128(42);
        let first = worktree_window_id(repository, Path::new("/w/agent-01"));
        assert_eq!(
            first,
            worktree_window_id(repository, Path::new("/w/AGENT-01"))
        );
        assert_ne!(
            first,
            worktree_window_id(repository, Path::new("/w/agent-02"))
        );
        assert_ne!(first, repository);
        assert_ne!(
            first,
            worktree_window_id(Uuid::from_u128(43), Path::new("/w/agent-01"))
        );
    }

    fn worktree(path: &str) -> Worktree {
        Worktree {
            path: PathBuf::from(path),
            is_main: false,
            is_current: false,
            head: Head::Branch("main".to_owned()),
            head_commit: None,
            is_bare: false,
            is_locked: false,
            lock_reason: None,
            is_prunable: true,
            prunable_reason: None,
            state: WorktreeState::Missing,
            last_modified: None,
        }
    }

    #[test]
    fn merged_entries_keep_known_summaries() {
        let mut old = WorktreeEntry::new(canonical(Path::new("/w/a")), worktree("/w/a"));
        old.failed = true;
        let merged = merge_entries(&[old], vec![worktree("/w/a"), worktree("/w/b")]);
        assert!(merged[0].failed);
        assert!(!merged[1].failed);
        assert_eq!(merged[1].key, canonical(Path::new("/w/b")));
    }

    #[test]
    fn skipped_files_are_named_with_a_reason() {
        let skipped = |path: &str| SkippedFile {
            path: path.to_owned(),
            reason: "no commit yet".to_owned(),
        };
        assert_eq!(skipped_text(&[]), "");
        assert_eq!(
            skipped_text(&[skipped("nested/")]),
            "nested/ is not shown: no commit yet."
        );
        let many: Vec<SkippedFile> = ["a", "b", "c", "d"].map(skipped).into();
        assert_eq!(
            skipped_text(&many),
            "4 untracked items are not shown (a, b, c, …): no commit yet."
        );
        assert!(outdated_text("disk error").ends_with("failed: disk error"));
    }

    #[test]
    fn prune_texts_list_every_worktree() {
        let stale = [worktree("/w/old-spike"), worktree("/w/gone")];
        assert_eq!(prune_title(1), "Prune 1 stale worktree?");
        assert_eq!(prune_title(2), "Prune 2 stale worktrees?");
        let message = prune_message(&stale);
        assert!(message.contains(&format!("• {}", Path::new("/w/old-spike").display())));
        assert!(message.contains(&format!("• {}", Path::new("/w/gone").display())));
        assert!(message.starts_with("Git's records of these"));
        assert!(prune_message(&stale[..1]).starts_with("Git's record of this"));
        assert_eq!(prune_done(3), "Pruned 3 worktrees");
        assert_eq!(prune_done(1), "Pruned 1 worktree");
    }

    #[test]
    fn commits_show_short_ids_and_relative_times() {
        let commit = CommitSummary {
            id: "3f2a91c0123456789abcdef0123456789abcdef0"
                .parse::<CommitId>()
                .unwrap(),
            short_id: "3f2a91c".to_owned(),
            parents: Vec::new(),
            author_name: "Agent".to_owned(),
            author_email: "a@example.com".to_owned(),
            author_time: Timestamp {
                seconds: 1000,
                offset_seconds: 0,
            },
            subject: "added log".to_owned(),
        };
        let item = commit_item(&commit, 1000 + 7200);
        assert_eq!(item.short_id.as_str(), "3f2a91c");
        assert_eq!(item.subject.as_str(), "added log");
        assert_eq!(item.author.as_str(), "Agent");
        assert_eq!(item.when.as_str(), "2h");
    }
}
