use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use gitrooter_git::{CommitId, Diff, Stash};
use slint::ComponentHandle;

use crate::StashViewState;
use crate::relative_time::{now_seconds, relative_time};
use crate::requests::{Request, Requests};
use crate::windows::repository::diff_panes::{DiffEvent, DiffPane};
use crate::windows::repository::sidebar::stash_id;
use crate::windows::repository::stashes::{StashAction, StashRef, follow, stash_name, stash_title};
use crate::windows::repository::{ReloadKind, RepositoryController, RepositoryView};

pub struct StashesView {
    controller: Weak<RepositoryController>,
    diff: Rc<DiffPane>,
    shown: RefCell<Option<StashRef>>,
    pub(super) branching: RefCell<Option<StashRef>>,
    diff_requests: Requests,
}

impl StashesView {
    pub fn new(controller: Weak<RepositoryController>, diff: Rc<DiffPane>) -> StashesView {
        StashesView {
            controller,
            diff,
            shown: RefCell::new(None),
            branching: RefCell::new(None),
            diff_requests: Requests::default(),
        }
    }

    fn ui(&self, apply: impl FnOnce(&StashViewState)) {
        if let Some(controller) = self.controller.upgrade() {
            apply(&controller.workspace.window.global::<StashViewState>());
        }
    }

    pub fn shown(&self) -> Option<StashRef> {
        self.shown.borrow().clone()
    }

    pub(super) fn show(&self, stash: &Stash) {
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
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let request = self.diff_requests.start();
        let repository = Arc::clone(&controller.workspace.repository);
        let weak = Rc::downgrade(&controller);
        controller.workspace.spawn(
            move || repository.stash_diff(&id),
            move |result| {
                if let Some(controller) = weak.upgrade() {
                    controller.stashes.loaded(&request, result);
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
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let Some(shown) = self.shown() else {
            return;
        };
        let followed = {
            let snapshot = controller.workspace.snapshot();
            let stashes = snapshot.stashes.as_deref().unwrap_or_default();
            follow(&shown, stashes).and_then(|reference| stashes.get(reference.index).cloned())
        };
        match followed {
            Some(stash) => {
                *self.shown.borrow_mut() = Some(StashRef::of(&stash));
                self.show_header(&stash);
                controller
                    .workspace
                    .window
                    .set_sidebar_selected_id(stash_id(stash.index).into());
            }
            None => controller.leave_stash(),
        }
    }

    fn bind(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let ui = controller.workspace.window.global::<StashViewState>();
        let weak = Rc::downgrade(&controller);
        ui.on_action(move |id| {
            if let (Some(controller), Some(action)) = (weak.upgrade(), StashAction::parse(&id)) {
                let shown = controller.stashes.shown();
                controller.stash_command(shown, action);
            }
        });
        let weak = Rc::downgrade(&controller);
        ui.on_create_branch(move |name| {
            if let Some(controller) = weak.upgrade() {
                controller.create_stash_branch(name.trim().to_owned());
            }
        });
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
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let work_dir = controller.workspace.work_dir();
        match event {
            DiffEvent::OpenFile(file) => {
                controller
                    .workspace
                    .open_diff_file(&work_dir, self.diff.file_path(file));
            }
            DiffEvent::ShowHistory(file) => {
                controller.show_diff_file_history(&work_dir, None, self.diff.file_path(file));
            }
            _ => {}
        }
    }
}
