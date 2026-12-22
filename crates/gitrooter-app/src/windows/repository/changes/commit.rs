use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::{CommitDetails, CommitId};
use gitrooter_store::{AmendDraft, CommitMessage};
use slint::SharedString;

use crate::windows::repository::RepositoryController;
use crate::windows::repository::changes::commit_message::{
    CommitInput, blocked_reason, commit_label, commit_message, counter_text, split_message,
    summary_too_long,
};
use crate::windows::repository::changes::{Amending, ChangesView, global};

impl ChangesView {
    pub(super) fn restore_message(&self, controller: &Rc<RepositoryController>) {
        let saved = controller.workspace.window_state();
        show_message(controller, saved.commit_message);
        self.state.borrow_mut().unfinished_amend = saved.amend;
    }

    pub(super) fn resume_amend(&self, controller: &Rc<RepositoryController>) {
        let Some(unfinished) = self.state.borrow_mut().unfinished_amend.take() else {
            return;
        };
        let draft = shown_message(controller);
        let head = head_commit(controller).filter(|head| head.as_str() == unfinished.head);
        let Some(head) = head else {
            show_message(
                controller,
                message_after_amend_stopped(
                    unfinished.edited,
                    Some(unfinished.original),
                    Some(draft),
                ),
            );
            return;
        };
        {
            let mut state = self.state.borrow_mut();
            state.draft = Some(draft);
            state.amending = Some(Amending {
                head,
                loaded: Some(unfinished.original),
            });
        }
        show_message(controller, unfinished.edited);
        global(controller).set_amend(true);
    }

    pub(super) fn save_message(&self, controller: &Rc<RepositoryController>) {
        let shown = shown_message(controller);
        let (message, amend) = {
            let state = self.state.borrow();
            match &state.amending {
                Some(amending) => (
                    state.draft.clone().unwrap_or_default(),
                    amending.loaded.clone().map(|original| AmendDraft {
                        head: amending.head.to_string(),
                        original,
                        edited: shown,
                    }),
                ),
                None => (shown, state.unfinished_amend.clone()),
            }
        };
        let saved = controller.workspace.window_state();
        if saved.commit_message != message || saved.amend != amend {
            controller.workspace.update_window_state(|state| {
                state.commit_message = message;
                state.amend = amend;
            });
        }
    }

    pub(super) fn refresh_commit(&self, controller: &Rc<RepositoryController>) {
        self.save_message(controller);
        let ui = global(controller);
        let summary = ui.get_summary();
        let amend = ui.get_amend();
        let (staged, conflicts, busy) = {
            let state = self.state.borrow();
            (
                state.lists.staged.len(),
                state.lists.conflicted.len(),
                state.committing,
            )
        };
        let reason = blocked_reason(&CommitInput {
            summary: &summary,
            amend,
            staged,
            conflicts,
            busy,
        });
        let snapshot = controller.workspace.snapshot();
        let has_head = snapshot
            .status
            .as_ref()
            .is_some_and(|status| status.head.is_some());
        let has_remote = snapshot
            .remotes
            .as_ref()
            .is_some_and(|remotes| !remotes.is_empty());
        drop(snapshot);
        ui.set_counter_text(counter_text(&summary).into());
        ui.set_summary_too_long(summary_too_long(&summary));
        ui.set_can_commit(reason.is_none());
        ui.set_commit_hint(reason.unwrap_or_default().into());
        ui.set_commit_label(commit_label(staged, amend).into());
        ui.set_can_amend(has_head || amend);
        ui.set_can_push(has_remote);
        ui.set_committing(busy);
    }

    pub(super) fn amend_toggled(&self, controller: &Rc<RepositoryController>, amend: bool) {
        let ui = global(controller);
        if !amend {
            let draft = {
                let mut state = self.state.borrow_mut();
                state.amending = None;
                state.draft.take()
            };
            if let Some(draft) = draft {
                show_message(controller, draft);
            }
            self.refresh_commit(controller);
            return;
        }
        let Some(head) = head_commit(controller) else {
            ui.set_amend(false);
            self.refresh_commit(controller);
            return;
        };
        {
            let mut state = self.state.borrow_mut();
            state.unfinished_amend = None;
            state.draft = Some(shown_message(controller));
            state.amending = Some(Amending {
                head: head.clone(),
                loaded: None,
            });
        }
        self.refresh_commit(controller);
        let repository = Arc::clone(&controller.workspace.repository);
        let weak = Rc::downgrade(controller);
        controller.workspace.spawn(
            move || {
                let details = repository.commit_details(&head);
                (head, details)
            },
            move |(head, details)| {
                if let Some(controller) = weak.upgrade() {
                    controller
                        .changes
                        .amended_commit_loaded(&controller, &head, details);
                }
            },
        );
    }

    fn amended_commit_loaded(
        &self,
        controller: &Rc<RepositoryController>,
        head: &CommitId,
        details: gitrooter_git::Result<CommitDetails>,
    ) {
        let message = match details {
            Ok(details) => {
                let (summary, description) = split_message(&details.message);
                CommitMessage {
                    summary,
                    description,
                }
            }
            Err(error) => {
                controller.workspace.toasts.error(
                    "Could not read the last commit",
                    &error.to_string(),
                    "",
                );
                return;
            }
        };
        {
            let mut state = self.state.borrow_mut();
            let Some(amending) = state
                .amending
                .as_mut()
                .filter(|amending| amending.head == *head)
            else {
                return;
            };
            amending.loaded = Some(message.clone());
        }
        show_message(controller, message);
        self.refresh_commit(controller);
    }

    pub(super) fn stop_outdated_amend(&self, controller: &Rc<RepositoryController>) {
        let head = head_commit(controller);
        let (amending, draft) = {
            let mut state = self.state.borrow_mut();
            let outdated = !state.committing
                && state
                    .amending
                    .as_ref()
                    .is_some_and(|amending| head.as_ref() != Some(&amending.head));
            if !outdated {
                return;
            }
            (state.amending.take(), state.draft.take())
        };
        let message = message_after_amend_stopped(
            shown_message(controller),
            amending.and_then(|amending| amending.loaded),
            draft,
        );
        show_message(controller, message);
        global(controller).set_amend(false);
        let now = match &head {
            Some(head) => format!("The last commit is now {}", head.short()),
            None => "The last commit is gone".to_owned(),
        };
        controller.workspace.toasts.error(
            "Amend was turned off",
            &format!("{now}. Turn Amend on again to change it."),
            "",
        );
    }

    pub(super) fn commit(&self, controller: &Rc<RepositoryController>, push: bool) {
        self.refresh_commit(controller);
        let ui = global(controller);
        if !ui.get_can_commit() {
            return;
        }
        let Some(message) = commit_message(&ui.get_summary(), &ui.get_description()) else {
            return;
        };
        let amended = self
            .state
            .borrow()
            .amending
            .as_ref()
            .map(|amending| amending.head.clone());
        let amend = amended.is_some();
        if amend != ui.get_amend() {
            return;
        }
        let sign_off = ui.get_sign_off();
        self.state.borrow_mut().committing = true;
        self.refresh_commit(controller);
        let label = if amend { "Amend commit" } else { "Commit" };
        controller.run_git_action_then(
            label,
            move |git| {
                let repository = git.repository();
                let branch = repository.head_state()?.branch;
                let id = match &amended {
                    Some(head) => repository.commit_amend_expecting(head, &message, sign_off)?,
                    None => repository.commit(&message, false, sign_off)?,
                };
                Ok((id, branch))
            },
            move |controller, result| {
                let view = &controller.changes;
                view.state.borrow_mut().committing = false;
                if let Ok((id, branch)) = result {
                    let ui = global(controller);
                    let summary = ui.get_summary().trim().to_owned();
                    ui.set_summary(SharedString::new());
                    ui.set_description(SharedString::new());
                    ui.set_amend(false);
                    {
                        let mut state = view.state.borrow_mut();
                        state.draft = None;
                        state.amending = None;
                    }
                    controller.workspace.toasts.success(
                        if amend { "Amended" } else { "Committed" },
                        &format!("{} {summary}", id.short()),
                    );
                    if push {
                        controller.push_branch(branch);
                    }
                }
                view.refresh_commit(controller);
            },
        );
    }
}

fn head_commit(controller: &RepositoryController) -> Option<CommitId> {
    controller
        .workspace
        .snapshot()
        .status
        .as_ref()
        .and_then(|status| status.head.clone())
}

fn shown_message(controller: &RepositoryController) -> CommitMessage {
    let ui = global(controller);
    CommitMessage {
        summary: ui.get_summary().into(),
        description: ui.get_description().into(),
    }
}

fn show_message(controller: &RepositoryController, message: CommitMessage) {
    let ui = global(controller);
    ui.set_summary(message.summary.into());
    ui.set_description(message.description.into());
}

fn message_after_amend_stopped(
    current: CommitMessage,
    loaded: Option<CommitMessage>,
    draft: Option<CommitMessage>,
) -> CommitMessage {
    if loaded.as_ref() == Some(&current) {
        draft.unwrap_or_default()
    } else {
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_an_amend_restores_the_draft_unless_the_message_was_edited() {
        let text = |summary: &str| CommitMessage {
            summary: summary.to_owned(),
            description: String::new(),
        };
        assert_eq!(
            message_after_amend_stopped(text("old"), Some(text("old")), Some(text("draft"))),
            text("draft")
        );
        assert_eq!(
            message_after_amend_stopped(text("edited"), Some(text("old")), Some(text("draft"))),
            text("edited")
        );
        assert_eq!(
            message_after_amend_stopped(text("draft"), None, Some(text("draft"))),
            text("draft")
        );
    }
}
