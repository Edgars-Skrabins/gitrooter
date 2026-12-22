use slint::SharedString;

use crate::windows::repository::model_sync::sync_model;
use crate::windows::repository::worktrees::WorktreesState;
use crate::windows::repository::worktrees::diff_mode::{
    DiffMode, branch_choices, filter_choices, resolve_base, save_base,
};

impl WorktreesState {
    pub(super) fn resolve_default_base(&self) {
        let (Some(controller), Some(repository)) = (self.controller.upgrade(), self.repository())
        else {
            return;
        };
        let weak = self.this.clone();
        controller.workspace.spawn(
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

    pub(super) fn branches_reloaded(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let Some(branches) = controller
            .workspace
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

    pub(super) fn refresh_branch_choices(&self) {
        let choices = self.choices.borrow();
        let filtered = filter_choices(
            choices.as_deref().unwrap_or_default(),
            &self.branch_filter.borrow(),
        );
        let items: Vec<SharedString> = filtered.into_iter().map(SharedString::from).collect();
        sync_model(&self.branches, items);
    }

    pub(super) fn set_base(&self, base: &str) {
        *self.saved_base.borrow_mut() = Some(base.to_owned());
        if let Some(controller) = self.controller.upgrade() {
            controller
                .workspace
                .update_window_state(|state| save_base(state, base));
        }
        if self.update_base() {
            self.base_changed();
        }
    }
}
