mod activity;
mod base;
mod bindings;
mod cleanup;
mod diff;
mod diff_mode;
mod opening;
mod rows;
mod summaries;
mod summary_queue;

pub use self::diff_mode::filter_choices;
pub use self::opening::worktree_name;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gitrooter_git::{Diff, Worktree};
use gitrooter_watch::ChangeSet;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::model_index::{count, moved};
use crate::relative_time::now_seconds;
use crate::requests::Requests;
use crate::windows::repository::diff_panes::{DiffEvent, DiffPane};
use crate::windows::repository::model_sync::sync_model;
use crate::windows::repository::pull_requests::BranchPullRequest;
use crate::windows::repository::watching::canonical;
use crate::windows::repository::worktrees::diff_mode::{DiffMode, saved_choice};
use crate::windows::repository::worktrees::rows::{
    RowContext, SortOrder, WorktreeEntry, list_item, missing_entries, missing_item,
    visible_entries, with_pull_request,
};
use crate::windows::repository::worktrees::summary_queue::{SUMMARY_CONCURRENCY, SummaryQueue};
use crate::windows::repository::{ReloadKind, RepositoryView, Workspace};
use crate::{
    MissingWorktreeItem, WorkspaceTab, WorktreeCommitItem, WorktreeListItem, WorktreesViewState,
};

const ACTIVITY_REFRESH: Duration = Duration::from_secs(15);
const LIST_SPLITTER: &str = "worktrees";
const DEFAULT_LIST_WIDTH: f32 = 290.0;
const DEFAULT_PATH_CHARS: usize = 48;

impl WorktreesView {
    pub fn show_pull_requests(&self, pull_requests: HashMap<String, BranchPullRequest>) {
        *self.pull_requests.borrow_mut() = pull_requests;
        self.refresh_rows();
        self.refresh_detail();
    }

    pub fn reveal(&self, path: &Path) {
        self.reveal_key(canonical(path));
    }
}

impl RepositoryView for WorktreesView {
    fn on_diff(&self, event: DiffEvent) {
        match event {
            DiffEvent::OpenFile(file) => self.open_diff_file(file),
            DiffEvent::ShowHistory(file) => self.show_file_history(file),
            _ => {}
        }
    }

    fn start(&self) {
        self.set_up();
    }

    fn on_shown(&self) {
        self.shown();
    }

    fn on_reloaded(&self, kind: ReloadKind) {
        match kind {
            ReloadKind::Worktrees => self.worktrees_reloaded(),
            ReloadKind::Branches => self.branches_reloaded(),
            _ => {}
        }
    }

    fn on_change(&self, changes: &ChangeSet) {
        self.changed(changes);
    }
}

#[derive(Debug, Default)]
struct Load {
    running: bool,
    again: bool,
    stale: bool,
    requests: Requests,
}

pub struct WorktreesView {
    workspace: Rc<Workspace>,
    this: Weak<Self>,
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
    pull_requests: RefCell<HashMap<String, BranchPullRequest>>,
    diff: Rc<DiffPane>,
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

impl WorktreesView {
    pub fn new(workspace: &Rc<Workspace>, diff: Rc<DiffPane>) -> Rc<WorktreesView> {
        Rc::new_cyclic(|this| WorktreesView {
            workspace: Rc::clone(workspace),
            this: this.clone(),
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
            pull_requests: RefCell::new(HashMap::new()),
            diff,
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
        })
    }

    fn ui(&self, apply: impl FnOnce(&WorktreesViewState)) {
        apply(&self.workspace.window.global::<WorktreesViewState>());
    }

    fn visible(&self) -> bool {
        self.workspace.window.get_selected_tab() == WorkspaceTab::Worktrees
    }

    fn set_up(&self) {
        let window_state = self.workspace.window_state();
        let (mode, saved_base) = saved_choice(&window_state);
        self.mode.set(mode);
        *self.saved_base.borrow_mut() = saved_base;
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
            ui.set_diff_mode(mode.index());
            ui.set_list_width(list_width);
        });
        self.bind();
        self.resolve_default_base();
        let weak = self.this.clone();
        self.activity_timer
            .start(TimerMode::Repeated, ACTIVITY_REFRESH, move || {
                if let Some(view) = weak.upgrade()
                    && view.visible()
                {
                    view.refresh_rows();
                    view.find_moved_worktrees();
                    if view.diff_outdated.get() {
                        view.request_diff(false);
                    }
                }
            });
        self.branches_reloaded();
        self.worktrees_reloaded();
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
        let Some(worktrees) = self.workspace.snapshot().worktrees.clone() else {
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

    fn move_selection(&self, rows: i32) {
        let selected = self
            .workspace
            .window
            .global::<WorktreesViewState>()
            .get_selected_id();
        let position = self.rows.iter().position(|row| row.id == selected);
        let next = position.map_or(0, |position| moved(position, rows, self.rows.row_count()));
        if let Some(row) = self.rows.row_data(next) {
            self.select(&row.id);
            self.reveal_selected();
        }
    }

    fn reveal_key(&self, key: PathBuf) {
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
        self.diff.scroll_to(0.0, 0.0);
        self.ui(|ui| {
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
            .map(|entry| {
                let pull_request = self.pull_request_of(entry);
                with_pull_request(list_item(entry, &context), pull_request)
            })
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
        let position = self.rows.iter().position(|row| row.id == selected_id);
        self.ui(|ui| {
            ui.set_total(count(total));
            ui.set_selected_index(position.map_or(-1, count));
            ui.set_selected_id(selected_id.into());
        });
    }

    fn pull_request_of(&self, entry: &WorktreeEntry) -> Option<BranchPullRequest> {
        let name = entry.branch_name()?;
        self.pull_requests.borrow().get(name).cloned()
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
        let summary = self.diff.totals();
        let ready = self.diff_ready.get();
        let pull_request = entry.as_ref().and_then(|entry| self.pull_request_of(entry));
        self.ui(|ui| {
            ui.set_has_selection(entry.is_some());
            let Some(entry) = entry else {
                return;
            };
            ui.set_detail_name(entry.name().into());
            ui.set_detail_pull_request(pull_request.as_ref().map_or(0, BranchPullRequest::shown));
            ui.set_detail_pull_request_text(
                pull_request
                    .map(|one| format!("#{} {}", one.number, one.state))
                    .unwrap_or_default()
                    .into(),
            );
            ui.set_detail_branch(entry.head_text().into());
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

#[cfg(test)]
mod tests {
    use gitrooter_git::{Head, WorktreeState};

    use super::*;

    fn worktree(path: &str) -> Worktree {
        Worktree {
            path: PathBuf::from(path),
            is_main: false,
            is_current: false,
            head: Some(Head::Branch("main".to_owned())),
            problem: None,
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
}
