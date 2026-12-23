use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use gitrooter_git::{CommitId, Diff, Stash};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::model_index::{count, index};
use crate::relative_time::{now_seconds, relative_time_short};
use crate::requests::{Request, Requests};
use crate::windows::repository::diff_panes::{DiffEvent, DiffPane};
use crate::windows::repository::handlers::{handler0, handler1};
use crate::windows::repository::model_sync::sync_model;
use crate::windows::repository::ref_tree::stash_id;
use crate::windows::repository::stashes::{
    StashAction, StashRef, follow, stash_detail, stash_name, stash_title,
};
use crate::windows::repository::{ReloadKind, RepositoryView, Workspace};
use crate::{StashRow, StashViewState, WorkspaceTab};

const LIST_SPLITTER: &str = "stashes";

pub struct StashesView {
    pub(super) workspace: Rc<Workspace>,
    pub(super) this: Weak<Self>,
    diff: Rc<DiffPane>,
    rows: Rc<VecModel<StashRow>>,
    shown: RefCell<Option<StashRef>>,
    loaded: RefCell<Option<CommitId>>,
    pub(super) branching: RefCell<Option<StashRef>>,
    diff_requests: Requests,
}

impl StashesView {
    pub fn new(workspace: &Rc<Workspace>, diff: Rc<DiffPane>) -> Rc<StashesView> {
        Rc::new_cyclic(|this| StashesView {
            workspace: Rc::clone(workspace),
            this: this.clone(),
            diff,
            rows: Rc::new(VecModel::default()),
            shown: RefCell::new(None),
            loaded: RefCell::new(None),
            branching: RefCell::new(None),
            diff_requests: Requests::default(),
        })
    }

    fn ui(&self, apply: impl FnOnce(&StashViewState)) {
        apply(&self.workspace.window.global::<StashViewState>());
    }

    pub fn shown(&self) -> Option<StashRef> {
        self.shown.borrow().clone()
    }

    fn visible(&self) -> bool {
        self.workspace.window.get_selected_tab() == WorkspaceTab::Stashes
    }

    fn stash_at(&self, index: usize) -> Option<Stash> {
        let snapshot = self.workspace.snapshot();
        snapshot.stashes.as_ref()?.get(index).cloned()
    }

    pub(super) fn display(&self, stash: &Stash) {
        let reference = StashRef::of(stash);
        *self.shown.borrow_mut() = Some(reference.clone());
        self.ui(|ui| {
            ui.set_selected_index(count(stash.index));
            ui.set_name(stash_name(stash.index).into());
            ui.set_message(stash_title(stash).into());
        });
        if !self.visible() || self.loaded.borrow().as_ref() == Some(&reference.id) {
            return;
        }
        *self.loaded.borrow_mut() = Some(reference.id.clone());
        self.diff.clear();
        self.diff.set_loading(true);
        self.diff.scroll_to(0.0, 0.0);
        self.ui(|ui| ui.set_diff_error("".into()));
        self.load(reference.id);
    }

    fn clear(&self) {
        *self.shown.borrow_mut() = None;
        *self.loaded.borrow_mut() = None;
        self.diff_requests.outdate();
        self.diff.clear();
        self.ui(|ui| ui.set_selected_index(-1));
    }

    fn refresh_rows(&self) {
        let now = now_seconds();
        let rows = self
            .workspace
            .snapshot()
            .stashes
            .iter()
            .flatten()
            .map(|stash| StashRow {
                id: stash_id(stash.index).into(),
                title: stash_title(stash).into(),
                detail: stash_detail(stash).into(),
                age: relative_time_short(now, stash.time.seconds).into(),
            })
            .collect();
        sync_model(&self.rows, rows);
    }

    fn load(&self, id: CommitId) {
        let request = self.diff_requests.start();
        let repository = Arc::clone(&self.workspace.repository);
        let weak = self.this.clone();
        self.workspace.spawn(
            move || repository.stash_diff(&id),
            move |result| {
                if let Some(view) = weak.upgrade() {
                    view.loaded(&request, result);
                }
            },
        );
    }

    fn loaded(&self, request: &Request, result: gitrooter_git::Result<Diff>) {
        if !request.is_latest() {
            return;
        }
        match result {
            Ok(diff) => {
                self.diff.show(diff);
                self.ui(|ui| ui.set_diff_error("".into()));
            }
            Err(error) => {
                tracing::warn!(%error, "could not load the stash diff");
                self.diff.clear();
                self.diff.set_loading(false);
                self.ui(|ui| ui.set_diff_error(error.to_string().into()));
            }
        }
    }

    fn stashes_reloaded(&self) {
        self.refresh_rows();
        self.ui(|ui| ui.set_loaded(true));
        let shown = self.shown();
        let followed = shown.as_ref().and_then(|shown| {
            let snapshot = self.workspace.snapshot();
            follow(shown, snapshot.stashes.as_deref().unwrap_or_default())
        });
        let index = match (&followed, &shown) {
            (Some(stash), _) => stash.index,
            (None, Some(gone)) => gone.index.min(self.stash_count().saturating_sub(1)),
            (None, None) => 0,
        };
        match self.stash_at(index) {
            Some(stash) => self.display(&stash),
            None => self.clear(),
        }
    }

    fn stash_count(&self) -> usize {
        self.workspace
            .snapshot()
            .stashes
            .as_ref()
            .map_or(0, Vec::len)
    }

    fn bind(&self) {
        let ui = self.workspace.window.global::<StashViewState>();
        ui.set_rows(ModelRc::from(Rc::clone(&self.rows)));
        if let Some(width) = self.workspace.splitter(LIST_SPLITTER) {
            ui.set_list_width(width);
        }
        ui.on_row_selected(handler1(&self.this, |view, position: i32| {
            if let Some(stash) = view.stash_at(index(position)) {
                view.display(&stash);
            }
        }));
        ui.on_list_resized(handler1(&self.this, |view, width: f32| {
            view.workspace.save_splitter(LIST_SPLITTER, width);
        }));
        ui.on_stash_requested(handler0(&self.this, |view| view.open_stash()));
        ui.on_action(handler1(&self.this, |view, id: SharedString| {
            if let Some(action) = StashAction::parse(&id) {
                view.stash_command(view.shown(), action);
            }
        }));
        ui.on_create_branch(handler1(&self.this, |view, name: SharedString| {
            view.create_stash_branch(name.trim().to_owned());
        }));
    }
}

impl RepositoryView for StashesView {
    fn start(&self) {
        self.bind();
    }

    fn on_shown(&self) {
        self.refresh_rows();
        if let Some(stash) = self.shown().and_then(|shown| self.stash_at(shown.index)) {
            self.display(&stash);
        }
    }

    fn on_reloaded(&self, kind: ReloadKind) {
        if kind == ReloadKind::Stashes {
            self.stashes_reloaded();
        }
    }

    fn on_diff(&self, event: DiffEvent) {
        let work_dir = self.workspace.work_dir();
        match event {
            DiffEvent::OpenFile(file) => {
                self.workspace
                    .open_diff_file(&work_dir, self.diff.file_path(file));
            }
            DiffEvent::ShowHistory(file) => {
                self.workspace
                    .show_file_history(&work_dir, None, self.diff.file_path(file));
            }
            _ => {}
        }
    }
}
