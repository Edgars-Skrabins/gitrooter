mod actions;
mod anchor;
mod bindings;
mod commit_details;
mod dates;
mod details;
mod graph_paths;
mod loading;
mod navigation;
mod query;
mod rows;

use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::{Rc, Weak};
use std::time::Duration;

use gitrooter_git::{
    CancelFlag, CommitDetails, CommitId, GraphRow, Head, HeadState, LogReader, RefLabel,
};
use slint::{ComponentHandle, Model, ModelRc, Timer, VecModel};

use crate::model_index::{count, index};
use crate::requests::Requests;
use crate::windows::repository::diff_panes::{DiffEvent, DiffPane};
use crate::windows::repository::history::actions::RefClick;
use crate::windows::repository::history::details::commit_view;
use crate::windows::repository::history::graph_paths::GraphScale;
use crate::windows::repository::history::query::{
    HistoryFilter, Scope, local_branch_names, scope_index, scope_items,
};
use crate::windows::repository::history::rows::HistoryRows;
use crate::windows::repository::{
    ReloadKind, RepositoryController, RepositorySnapshot, RepositoryView,
};
use crate::{HistoryRow, HistoryViewState, WorkspaceTab};

pub use dates::absolute_date;

const RELOAD_DELAY: Duration = Duration::from_millis(100);
const DETAILS_DELAY: Duration = Duration::from_millis(60);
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
    reader: Option<LogReader>,
    reading: CancelFlag,
    branch_names: Vec<String>,
    refs_signature: Option<u64>,
    has_more: bool,
    loading: bool,
    shown_end: usize,
    pages: Requests,
    selection: Option<Selection>,
    pending: Option<CommitId>,
    details: Option<CommitDetails>,
    details_requests: Requests,
    file: Option<usize>,
    diff_requests: Requests,
    menu_commit: Option<GraphRow>,
    menu_head: Option<HeadState>,
    menu_ref: Option<(RefLabel, GraphRow)>,
    ref_click: Option<RefClick>,
}

pub struct HistoryView {
    controller: Weak<RepositoryController>,
    rows: Rc<HistoryRows>,
    diff: Rc<DiffPane>,
    state: RefCell<HistoryState>,
    reveal: Cell<i32>,
    stale: Cell<bool>,
    search_timer: Timer,
    reload_timer: Timer,
    release_timer: Timer,
    details_timer: Timer,
}

impl HistoryView {
    pub fn new(controller: Weak<RepositoryController>, diff: Rc<DiffPane>) -> HistoryView {
        HistoryView {
            controller,
            rows: Rc::new(HistoryRows::default()),
            diff,
            state: RefCell::new(HistoryState::default()),
            reveal: Cell::new(0),
            stale: Cell::new(false),
            search_timer: Timer::default(),
            reload_timer: Timer::default(),
            release_timer: Timer::default(),
            details_timer: Timer::default(),
        }
    }

    pub fn selected_commit(&self) -> Option<CommitId> {
        match &self.state.borrow().selection {
            Some(Selection::Commit(id)) => Some(id.clone()),
            _ => None,
        }
    }

    fn restore_layout(&self, controller: &Rc<RepositoryController>) {
        let ui = state_of(controller);
        let state = controller.workspace.window_state();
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
        ui.set_details_right(state.view_choice(DETAILS_RIGHT).unwrap_or_default());
        ui.set_details_visible(state.view_choice(DETAILS).unwrap_or(true));
    }

    fn refs_changed(&self, controller: &Rc<RepositoryController>) {
        let signature = refs_signature(&controller.workspace.snapshot());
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

    fn visible(&self, controller: &RepositoryController) -> bool {
        controller.workspace.window.get_selected_tab() == WorkspaceTab::History
    }

    fn update_uncommitted(&self, controller: &Rc<RepositoryController>) {
        let files = controller
            .workspace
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
        let may_arrive =
            self.state.borrow().loading && matches!(selection, Some(Selection::Commit(_)));
        if index.is_none() && may_arrive {
            return;
        }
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

    fn branches_reloaded(&self, controller: &Rc<RepositoryController>) {
        let names = local_branch_names(
            controller
                .workspace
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
            .workspace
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
        ui.set_loading(true);
        self.rows
            .set_show_remotes(self.state.borrow().filter.show_remotes);
        self.rows.set_scale(GraphScale {
            lane_width: ui.get_lane_width(),
            row_height: ui.get_row_height(),
        });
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

    fn on_diff(&self, event: DiffEvent) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        match event {
            DiffEvent::OptionsChanged => self.reload_diff(&controller),
            DiffEvent::OpenFile(file) => {
                controller
                    .workspace
                    .open_diff_file(&controller.workspace.work_dir(), self.diff.file_path(file));
            }
            DiffEvent::ShowHistory(file) => controller.workspace.show_file_history(
                &controller.workspace.work_dir(),
                self.selected_commit(),
                self.diff.file_path(file),
            ),
            DiffEvent::SelectionChanged | DiffEvent::HunkAction { .. } => {}
        }
    }
}

fn state_of(controller: &RepositoryController) -> HistoryViewState<'_> {
    controller.workspace.window.global::<HistoryViewState>()
}

fn with_view(
    weak: &Weak<RepositoryController>,
    action: impl FnOnce(&HistoryView, &Rc<RepositoryController>),
) {
    if let Some(controller) = weak.upgrade() {
        action(&controller.history, &controller);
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

#[cfg(test)]
mod tests {
    use gitrooter_git::{Branch, Operation, RepositoryInfo};

    use super::*;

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
