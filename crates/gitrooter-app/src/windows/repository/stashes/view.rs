use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use gitrooter_git::{CommitId, Diff, Stash};
use slint::{ComponentHandle, SharedString};

use crate::StashViewState;
use crate::relative_time::{now_seconds, relative_time};
use crate::requests::{Request, Requests};
use crate::windows::repository::diff_panes::{DiffEvent, DiffPane};
use crate::windows::repository::handlers::{handler0, handler1};
use crate::windows::repository::sidebar::stash_id;
use crate::windows::repository::stashes::{StashAction, StashRef, follow, stash_name, stash_title};
use crate::windows::repository::{ReloadKind, RepositoryView, Workspace};

pub struct StashesView {
    pub(super) workspace: Rc<Workspace>,
    pub(super) this: Weak<Self>,
    diff: Rc<DiffPane>,
    shown: RefCell<Option<StashRef>>,
    pub(super) branching: RefCell<Option<StashRef>>,
    diff_requests: Requests,
}

impl StashesView {
    pub fn new(workspace: &Rc<Workspace>, diff: Rc<DiffPane>) -> Rc<StashesView> {
        Rc::new_cyclic(|this| StashesView {
            workspace: Rc::clone(workspace),
            this: this.clone(),
            diff,
            shown: RefCell::new(None),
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

    pub(super) fn display(&self, stash: &Stash) {
        let reference = StashRef::of(stash);
        let same = self
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|shown| shown.id == reference.id);
        *self.shown.borrow_mut() = Some(reference.clone());
        self.show_header(stash);
        if same {
            return;
        }
        self.diff.clear();
        self.diff.set_loading(true);
        self.diff.scroll_to(0.0, 0.0);
        self.ui(|ui| ui.set_diff_error("".into()));
        self.load(reference.id);
    }

    fn show_header(&self, stash: &Stash) {
        let now = now_seconds();
        self.ui(|ui| {
            ui.set_name(stash_name(stash.index).into());
            ui.set_message(stash_title(stash).into());
            ui.set_branch(stash.branch.clone().unwrap_or_default().into());
            ui.set_time(relative_time(now, stash.time.seconds).into());
            ui.set_short_id(stash.id.short().into());
        });
    }

    pub(super) fn clear(&self) {
        *self.shown.borrow_mut() = None;
        self.diff_requests.outdate();
        self.diff.clear();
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
        let Some(shown) = self.shown() else {
            return;
        };
        let followed = {
            let snapshot = self.workspace.snapshot();
            let stashes = snapshot.stashes.as_deref().unwrap_or_default();
            follow(&shown, stashes).and_then(|reference| stashes.get(reference.index).cloned())
        };
        match followed {
            Some(stash) => {
                *self.shown.borrow_mut() = Some(StashRef::of(&stash));
                self.show_header(&stash);
                self.workspace
                    .window
                    .set_sidebar_selected_id(stash_id(stash.index).into());
            }
            None => self.leave(),
        }
    }

    fn bind(&self) {
        let ui = self.workspace.window.global::<StashViewState>();
        ui.on_action(handler1(&self.this, |view, id: SharedString| {
            if let Some(action) = StashAction::parse(&id) {
                view.stash_command(view.shown(), action);
            }
        }));
        ui.on_create_branch(handler1(&self.this, |view, name: SharedString| {
            view.create_stash_branch(name.trim().to_owned());
        }));
        ui.on_closed(handler0(&self.this, |view| view.leave()));
    }
}

impl RepositoryView for StashesView {
    fn start(&self) {
        self.bind();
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
