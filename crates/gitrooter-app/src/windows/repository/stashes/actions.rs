use std::rc::Rc;

use gitrooter_git::{CommitId, Error};
use slint::ComponentHandle;

use crate::windows::repository::sidebar::stash_id;
use crate::windows::repository::stashes::{NO_FILES, StashAction, StashRef, follow, stash_title};
use crate::windows::repository::{Confirmation, RepositoryController};
use crate::{RepositoryDialog, StashViewState, WorkspaceTab};

impl RepositoryController {
    pub fn show_stash(self: &Rc<Self>, index: usize) {
        let stash = self
            .workspace
            .snapshot()
            .stashes
            .as_deref()
            .and_then(|stashes| stashes.get(index).cloned());
        let Some(stash) = stash else {
            return;
        };
        self.files.close();
        self.stashes.show(&stash);
        self.workspace.window.set_stash_shown(true);
        self.workspace
            .window
            .set_sidebar_selected_id(stash_id(stash.index).into());
    }

    pub fn show_stash_by_id(self: &Rc<Self>, id: &CommitId) {
        let index = self
            .workspace
            .snapshot()
            .stashes
            .iter()
            .flatten()
            .find(|stash| stash.id == *id)
            .map(|stash| stash.index);
        match index {
            Some(index) => self.show_stash(index),
            None => self
                .workspace
                .toasts
                .info("Stash not found", "It was applied or dropped already."),
        }
    }

    pub fn close_stash(&self) -> bool {
        if !self.workspace.window.get_stash_shown() {
            return false;
        }
        self.workspace.window.set_stash_shown(false);
        self.stashes.clear();
        true
    }

    pub(super) fn leave_stash(self: &Rc<Self>) {
        if self.close_stash() {
            let tab = self.workspace.window.get_selected_tab();
            self.show_tab(tab);
            self.view(tab).on_shown();
        }
    }

    fn followed(&self, stash: StashRef) -> StashRef {
        let snapshot = self.workspace.snapshot();
        follow(&stash, snapshot.stashes.as_deref().unwrap_or_default()).unwrap_or(stash)
    }

    pub fn stash_command(self: &Rc<Self>, stash: Option<StashRef>, action: StashAction) {
        if action == StashAction::Push {
            self.open_stash();
            return;
        }
        let Some(stash) = stash else {
            return;
        };
        match action {
            StashAction::Push => {}
            StashAction::Apply => self.apply_stash(stash),
            StashAction::Pop => self.pop_stash(stash),
            StashAction::Drop => self.drop_stash(stash),
            StashAction::Branch => self.open_stash_branch(stash),
        }
    }

    pub fn open_stash(self: &Rc<Self>) {
        let clean = self
            .workspace
            .snapshot()
            .status
            .as_ref()
            .is_some_and(|status| status.files.is_empty());
        if clean {
            self.workspace
                .toasts
                .info("Nothing to stash", "There are no local changes.");
            return;
        }
        self.workspace.open_dialog(RepositoryDialog::Stash);
    }

    pub fn stash(self: &Rc<Self>, message: String, include_untracked: bool, keep_index: bool) {
        if self.workspace.window.get_dialog_busy() {
            return;
        }
        self.workspace.window.set_dialog_busy(true);
        self.run_git_action_then(
            "Stash",
            move |action| {
                let message = (!message.is_empty()).then_some(message.as_str());
                action
                    .repository()
                    .stash_push(message, include_untracked, keep_index, NO_FILES)
                    .map(|_| ())
            },
            move |controller, result| {
                controller.workspace.window.set_dialog_busy(false);
                if result.is_ok() {
                    controller.workspace.close_dialog();
                    let message = if keep_index {
                        "Staged changes were kept in the working copy."
                    } else {
                        "The working copy is clean again."
                    };
                    controller
                        .workspace
                        .toasts
                        .success("Changes stashed", message);
                }
            },
        );
    }

    fn run_stash_action(
        self: &Rc<Self>,
        label: &'static str,
        stash: StashRef,
        work: fn(&gitrooter_git::Repository, &StashRef) -> gitrooter_git::Result<()>,
        done: impl FnOnce(&Rc<Self>, &StashRef) + 'static,
    ) {
        let stash = self.followed(stash);
        self.set_stash_busy(true);
        let target = stash.clone();
        self.run_git_action_then(
            label,
            move |action| work(action.repository(), &target),
            move |controller, result| {
                controller.set_stash_busy(false);
                if result.is_ok() {
                    done(controller, &stash);
                }
            },
        );
    }

    fn apply_stash(self: &Rc<Self>, stash: StashRef) {
        self.run_stash_action(
            "Apply stash",
            stash,
            |repository, stash| repository.stash_apply(stash.index, &stash.id),
            |controller, stash| {
                controller.workspace.toasts.success(
                    "Stash applied",
                    &format!("{} was applied and kept.", stash.name()),
                );
            },
        );
    }

    fn pop_stash(self: &Rc<Self>, stash: StashRef) {
        self.run_stash_action(
            "Pop stash",
            stash,
            |repository, stash| repository.stash_pop(stash.index, &stash.id),
            |controller, stash| {
                controller.workspace.toasts.success(
                    "Stash popped",
                    &format!("{} was applied and dropped.", stash.name()),
                );
                if controller
                    .stashes
                    .shown()
                    .is_some_and(|shown| shown.id == stash.id)
                {
                    controller.select_tab(WorkspaceTab::Changes);
                }
            },
        );
    }

    fn drop_stash(self: &Rc<Self>, stash: StashRef) {
        let title = self
            .workspace
            .snapshot()
            .stashes
            .as_deref()
            .and_then(|stashes| stashes.iter().find(|candidate| candidate.id == stash.id))
            .map(stash_title)
            .unwrap_or_else(|| stash.name());
        let confirmation = Confirmation {
            title: format!("Drop {}?", stash.name()),
            message: format!(
                "“{title}” is deleted. Its changes cannot be recovered from GitRooter."
            ),
            confirm_text: "Drop stash".to_owned(),
            danger: true,
        };
        self.confirm(confirmation, move |controller| {
            controller.run_stash_action(
                "Drop stash",
                stash,
                |repository, stash| repository.stash_drop(stash.index, &stash.id),
                |controller, stash| {
                    controller
                        .workspace
                        .toasts
                        .info("Stash dropped", &format!("{} was deleted.", stash.name()));
                },
            );
        });
    }

    fn open_stash_branch(self: &Rc<Self>, stash: StashRef) {
        self.workspace
            .window
            .global::<StashViewState>()
            .set_branch_dialog_stash(stash.name().into());
        *self.stashes.branching.borrow_mut() = Some(stash);
        self.workspace.open_dialog(RepositoryDialog::StashBranch);
    }

    pub(super) fn create_stash_branch(self: &Rc<Self>, name: String) {
        if name.is_empty() || self.workspace.window.get_dialog_busy() {
            return;
        }
        let Some(stash) = self.stashes.branching.borrow().clone() else {
            return;
        };
        let stash = self.followed(stash);
        self.workspace.window.set_dialog_busy(true);
        let created = name.clone();
        self.run_git_action_then(
            "Create branch from stash",
            move |action| {
                action
                    .repository()
                    .stash_branch(&name, stash.index, &stash.id)
            },
            move |controller, result| {
                controller.workspace.window.set_dialog_busy(false);
                if result.is_ok() {
                    controller.stashes.branching.borrow_mut().take();
                    controller.workspace.close_dialog();
                    controller.workspace.toasts.success(
                        "Branch created",
                        &format!("{created} is checked out with the stashed changes."),
                    );
                    controller.select_tab(WorkspaceTab::Changes);
                } else if matches!(result, Err(Error::StashBranchIncomplete { .. })) {
                    controller.stashes.branching.borrow_mut().take();
                    controller.workspace.close_dialog();
                    controller.select_tab(WorkspaceTab::Changes);
                }
            },
        );
    }

    fn set_stash_busy(&self, busy: bool) {
        self.workspace
            .window
            .global::<StashViewState>()
            .set_busy(busy);
    }
}
