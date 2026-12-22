use gitrooter_git::{CommitId, Error};
use slint::ComponentHandle;

use crate::windows::repository::handlers::{confirmed, finished};
use crate::windows::repository::sidebar::stash_id;
use crate::windows::repository::stashes::{
    NO_FILES, StashAction, StashRef, StashesView, follow, stash_title,
};
use crate::windows::repository::{Command, Confirmation};
use crate::{RepositoryDialog, StashViewState, WorkspaceTab};

impl StashesView {
    pub fn show_stash(&self, index: usize) {
        let stash = self
            .workspace
            .snapshot()
            .stashes
            .as_deref()
            .and_then(|stashes| stashes.get(index).cloned());
        let Some(stash) = stash else {
            return;
        };
        self.workspace.request(Command::CloseFile);
        self.display(&stash);
        self.workspace.window.set_stash_shown(true);
        self.workspace
            .window
            .set_sidebar_selected_id(stash_id(stash.index).into());
    }

    pub fn show_stash_by_id(&self, id: &CommitId) {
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

    pub fn close(&self) -> bool {
        if !self.workspace.window.get_stash_shown() {
            return false;
        }
        self.workspace.window.set_stash_shown(false);
        self.clear();
        true
    }

    pub(super) fn leave(&self) {
        if self.close() {
            self.workspace.request(Command::ReturnToTab);
        }
    }

    fn followed(&self, stash: StashRef) -> StashRef {
        let snapshot = self.workspace.snapshot();
        follow(&stash, snapshot.stashes.as_deref().unwrap_or_default()).unwrap_or(stash)
    }

    pub fn stash_command(&self, stash: Option<StashRef>, action: StashAction) {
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

    pub fn open_stash(&self) {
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

    pub fn stash(&self, message: String, include_untracked: bool, keep_index: bool) {
        if self.workspace.window.get_dialog_busy() {
            return;
        }
        self.workspace.window.set_dialog_busy(true);
        self.workspace.run_git_action_then(
            "Stash",
            move |action| {
                let message = (!message.is_empty()).then_some(message.as_str());
                action
                    .repository()
                    .stash_push(message, include_untracked, keep_index, NO_FILES)
                    .map(|_| ())
            },
            finished(&self.this, move |view, result| {
                view.workspace.window.set_dialog_busy(false);
                if result.is_ok() {
                    view.workspace.close_dialog();
                    let message = if keep_index {
                        "Staged changes were kept in the working copy."
                    } else {
                        "The working copy is clean again."
                    };
                    view.workspace.toasts.success("Changes stashed", message);
                }
            }),
        );
    }

    fn run_stash_action(
        &self,
        label: &'static str,
        stash: StashRef,
        work: fn(&gitrooter_git::Repository, &StashRef) -> gitrooter_git::Result<()>,
        done: impl FnOnce(&Self, &StashRef) + 'static,
    ) {
        let stash = self.followed(stash);
        self.set_stash_busy(true);
        let target = stash.clone();
        self.workspace.run_git_action_then(
            label,
            move |action| work(action.repository(), &target),
            finished(&self.this, move |view, result| {
                view.set_stash_busy(false);
                if result.is_ok() {
                    done(view, &stash);
                }
            }),
        );
    }

    fn apply_stash(&self, stash: StashRef) {
        self.run_stash_action(
            "Apply stash",
            stash,
            |repository, stash| repository.stash_apply(stash.index, &stash.id),
            |view, stash| {
                view.workspace.toasts.success(
                    "Stash applied",
                    &format!("{} was applied and kept.", stash.name()),
                );
            },
        );
    }

    fn pop_stash(&self, stash: StashRef) {
        self.run_stash_action(
            "Pop stash",
            stash,
            |repository, stash| repository.stash_pop(stash.index, &stash.id),
            |view, stash| {
                view.workspace.toasts.success(
                    "Stash popped",
                    &format!("{} was applied and dropped.", stash.name()),
                );
                if view.shown().is_some_and(|shown| shown.id == stash.id) {
                    view.workspace.select_tab(WorkspaceTab::Changes);
                }
            },
        );
    }

    fn drop_stash(&self, stash: StashRef) {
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
        self.workspace.confirm(
            confirmation,
            confirmed(&self.this, move |view| {
                view.run_stash_action(
                    "Drop stash",
                    stash,
                    |repository, stash| repository.stash_drop(stash.index, &stash.id),
                    |view, stash| {
                        view.workspace
                            .toasts
                            .info("Stash dropped", &format!("{} was deleted.", stash.name()));
                    },
                );
            }),
        );
    }

    fn open_stash_branch(&self, stash: StashRef) {
        self.workspace
            .window
            .global::<StashViewState>()
            .set_branch_dialog_stash(stash.name().into());
        *self.branching.borrow_mut() = Some(stash);
        self.workspace.open_dialog(RepositoryDialog::StashBranch);
    }

    pub(super) fn create_stash_branch(&self, name: String) {
        if name.is_empty() || self.workspace.window.get_dialog_busy() {
            return;
        }
        let Some(stash) = self.branching.borrow().clone() else {
            return;
        };
        let stash = self.followed(stash);
        self.workspace.window.set_dialog_busy(true);
        let created = name.clone();
        self.workspace.run_git_action_then(
            "Create branch from stash",
            move |action| {
                action
                    .repository()
                    .stash_branch(&name, stash.index, &stash.id)
            },
            finished(&self.this, move |view, result| {
                view.workspace.window.set_dialog_busy(false);
                if result.is_ok() {
                    view.branching.borrow_mut().take();
                    view.workspace.close_dialog();
                    view.workspace.toasts.success(
                        "Branch created",
                        &format!("{created} is checked out with the stashed changes."),
                    );
                    view.workspace.select_tab(WorkspaceTab::Changes);
                } else if matches!(result, Err(Error::StashBranchIncomplete { .. })) {
                    view.branching.borrow_mut().take();
                    view.workspace.close_dialog();
                    view.workspace.select_tab(WorkspaceTab::Changes);
                }
            }),
        );
    }

    fn set_stash_busy(&self, busy: bool) {
        self.workspace
            .window
            .global::<StashViewState>()
            .set_busy(busy);
    }
}
