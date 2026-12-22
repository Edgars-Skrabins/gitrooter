use std::sync::Arc;

use gitrooter_git::{CommitDetails, CommitId, Error};
use gitrooter_store::{AmendDraft, CommitMessage};

use crate::windows::repository::changes::commit_message::{
    CommitInput, blocked_reason, commit_label, commit_message, counter_text, split_message,
    summary_too_long,
};
use crate::windows::repository::changes::{Amending, ChangesView, global};
use crate::windows::repository::handlers::finished;
use crate::windows::repository::{Command, Workspace};

impl ChangesView {
    pub(super) fn restore_message(&self) {
        let saved = self.workspace.window_state();
        show_message(&self.workspace, saved.commit_message);
        self.state.borrow_mut().unfinished_amend = saved.amend;
    }

    pub(super) fn resume_amend(&self) {
        let Some(unfinished) = self.state.borrow_mut().unfinished_amend.take() else {
            return;
        };
        let draft = shown_message(&self.workspace);
        let head = head_commit(&self.workspace).filter(|head| head.as_str() == unfinished.head);
        let Some(head) = head else {
            show_message(
                &self.workspace,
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
        show_message(&self.workspace, unfinished.edited);
        global(&self.workspace).set_amend(true);
    }

    pub(super) fn save_message(&self) {
        let shown = shown_message(&self.workspace);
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
        let saved = self.workspace.window_state();
        if saved.commit_message != message || saved.amend != amend {
            self.workspace.update_window_state(|state| {
                state.commit_message = message;
                state.amend = amend;
            });
        }
    }

    pub(super) fn refresh_commit(&self) {
        self.save_message();
        let ui = global(&self.workspace);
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
        let snapshot = self.workspace.snapshot();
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

    pub(super) fn amend_toggled(&self, amend: bool) {
        let ui = global(&self.workspace);
        if !amend {
            let draft = {
                let mut state = self.state.borrow_mut();
                state.amending = None;
                state.draft.take()
            };
            if let Some(draft) = draft {
                show_message(&self.workspace, draft);
            }
            self.refresh_commit();
            return;
        }
        let Some(head) = head_commit(&self.workspace) else {
            ui.set_amend(false);
            self.refresh_commit();
            return;
        };
        {
            let mut state = self.state.borrow_mut();
            state.unfinished_amend = None;
            state.draft = Some(shown_message(&self.workspace));
            state.amending = Some(Amending {
                head: head.clone(),
                loaded: None,
            });
        }
        self.refresh_commit();
        let repository = Arc::clone(&self.workspace.repository);
        let weak = self.this.clone();
        self.workspace.spawn(
            move || {
                let details = repository.commit_details(&head);
                (head, details)
            },
            move |(head, details)| {
                if let Some(view) = weak.upgrade() {
                    view.amended_commit_loaded(&head, details);
                }
            },
        );
    }

    fn amended_commit_loaded(
        &self,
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
                self.workspace.toasts.error(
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
        show_message(&self.workspace, message);
        self.refresh_commit();
    }

    pub(super) fn stop_outdated_amend(&self) {
        let head = head_commit(&self.workspace);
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
            shown_message(&self.workspace),
            amending.and_then(|amending| amending.loaded),
            draft,
        );
        show_message(&self.workspace, message);
        global(&self.workspace).set_amend(false);
        let now = match &head {
            Some(head) => format!("The last commit is now {}", head.short()),
            None => "The last commit is gone".to_owned(),
        };
        self.workspace.toasts.error(
            "Amend was turned off",
            &format!("{now}. Turn Amend on again to change it."),
            "",
        );
    }

    pub(super) fn commit(&self, push: bool) {
        self.refresh_commit();
        let ui = global(&self.workspace);
        if !ui.get_can_commit() {
            return;
        }
        let shown = shown_message(&self.workspace);
        let Some(message) = commit_message(&shown.summary, &shown.description) else {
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
        self.refresh_commit();
        let label = if amend { "Amend commit" } else { "Commit" };
        self.workspace.run_git_action_then(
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
            finished(
                &self.this,
                move |view, result: gitrooter_git::Result<(CommitId, Option<String>)>| {
                    view.state.borrow_mut().committing = false;
                    if matches!(result, Ok(_) | Err(Error::AutostashConflict { .. })) {
                        view.committed(&shown);
                    }
                    if let Ok((id, branch)) = result {
                        let summary = shown.summary.trim();
                        view.workspace.toasts.success(
                            if amend { "Amended" } else { "Committed" },
                            &format!("{} {summary}", id.short()),
                        );
                        if push {
                            view.workspace.request(Command::PushBranch(branch));
                        }
                    }
                    view.refresh_commit();
                },
            ),
        );
    }

    fn committed(&self, message: &CommitMessage) {
        if shown_message(&self.workspace) == *message {
            show_message(&self.workspace, CommitMessage::default());
        }
        global(&self.workspace).set_amend(false);
        let mut state = self.state.borrow_mut();
        state.draft = None;
        state.amending = None;
    }
}

fn head_commit(workspace: &Workspace) -> Option<CommitId> {
    workspace
        .snapshot()
        .status
        .as_ref()
        .and_then(|status| status.head.clone())
}

fn shown_message(workspace: &Workspace) -> CommitMessage {
    let ui = global(workspace);
    CommitMessage {
        summary: ui.get_summary().into(),
        description: ui.get_description().into(),
    }
}

fn show_message(workspace: &Workspace, message: CommitMessage) {
    let ui = global(workspace);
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
