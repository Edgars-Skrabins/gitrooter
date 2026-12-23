use std::rc::Rc;

use gitrooter_git::Operation;
use slint::ComponentHandle;
use slint::platform::WindowEvent;

use crate::WorkspaceTab;
use crate::windows::WindowController;
use crate::windows::repository::sidebar::{
    SidebarTarget, VIEW_CHANGES, VIEW_HISTORY, VIEW_PULL_REQUESTS, VIEW_WORKTREES, parse_target,
};
use crate::windows::repository::title::operation_label;
use crate::windows::repository::{Confirmation, RepositoryController};
use crate::windows::toasts::ToastAction;

impl RepositoryController {
    pub fn close_window(&self) {
        self.workspace
            .window
            .window()
            .dispatch_event(WindowEvent::CloseRequested);
    }

    pub fn continue_operation(self: &Rc<Self>) {
        let operation = self.operation();
        let label = operation_label(operation);
        let Some(head) = self.workspace.expected_head() else {
            return;
        };
        self.workspace.window.set_operation_busy(true);
        self.run_git_action_then(
            format!("Continue {}", label.to_lowercase()),
            move |action| {
                let repository = action.repository();
                repository.expect_operation(operation)?;
                repository.expect_head(&head)?;
                repository.continue_operation()
            },
            move |controller, result| {
                controller.workspace.window.set_operation_busy(false);
                if result.is_ok() {
                    controller.dismiss_operation_reports(label);
                    controller
                        .workspace
                        .toasts
                        .success(&format!("{label} completed"), "The operation finished.");
                }
            },
        );
    }

    pub fn skip_commit(self: &Rc<Self>) {
        let operation = self.operation();
        let label = operation_label(operation);
        let lower = label.to_lowercase();
        let Some(head) = self.workspace.expected_head() else {
            return;
        };
        let confirmation = Confirmation {
            title: "Skip this commit?".to_owned(),
            message: format!(
                "The {lower} goes on without the commit it stopped at. Conflicts you resolved for that commit are discarded."
            ),
            confirm_text: "Skip commit".to_owned(),
            danger: true,
        };
        self.confirm(confirmation, move |controller| {
            controller.workspace.window.set_operation_busy(true);
            controller.run_git_action_then(
                "Skip commit",
                move |action| {
                    let repository = action.repository();
                    repository.expect_operation(operation)?;
                    repository.expect_head(&head)?;
                    repository.skip_commit()
                },
                move |controller, result| {
                    controller.workspace.window.set_operation_busy(false);
                    if result.is_ok() {
                        controller.dismiss_operation_reports(label);
                        controller
                            .workspace
                            .toasts
                            .success("Commit skipped", &format!("The {lower} finished."));
                    }
                },
            );
        });
    }

    fn dismiss_operation_reports(&self, label: &str) {
        self.workspace.toasts.dismiss_reports_of(label);
        self.workspace
            .toasts
            .dismiss_reports_of(&format!("Continue {}", label.to_lowercase()));
    }

    pub fn abort_operation(self: &Rc<Self>) {
        let operation = self.operation();
        let label = operation_label(operation);
        let lower = label.to_lowercase();
        let Some(head) = self.workspace.expected_head() else {
            return;
        };
        let confirmation = Confirmation {
            title: format!("Abort the {lower}?"),
            message: format!(
                "Everything the {lower} has changed so far is discarded and the branch returns to where it was before the {lower} started."
            ),
            confirm_text: format!("Abort {lower}"),
            danger: true,
        };
        self.confirm(confirmation, move |controller| {
            controller.workspace.window.set_operation_busy(true);
            controller.run_git_action_then(
                format!("Abort {lower}"),
                move |action| {
                    let repository = action.repository();
                    repository.expect_operation(operation)?;
                    repository.expect_head(&head)?;
                    repository.abort_operation()
                },
                move |controller, result| {
                    controller.workspace.window.set_operation_busy(false);
                    if result.is_ok() {
                        controller.dismiss_operation_reports(label);
                        controller.workspace.toasts.info(
                            &format!("{label} aborted"),
                            "The branch is back where it was.",
                        );
                    }
                },
            );
        });
    }

    pub(super) fn menu_activated(self: &Rc<Self>, id: &str) {
        match id {
            "launcher" => self.workspace.show_launcher(),
            "settings" => self.settings_state().invoke_show(),
            "close" => self.close_window(),
            other => tracing::debug!(id = other, "unknown menu entry"),
        }
    }

    pub(super) fn toast_action(self: &Rc<Self>, id: i32, index: usize) {
        match self.workspace.toasts.action(id, index) {
            Some(ToastAction::ShowAccounts) => self.settings_state().invoke_show_accounts(),
            Some(ToastAction::ShowWorktree(path)) => self.show_worktree(&path),
            Some(ToastAction::ShowStash(id)) => self.stashes.show_stash_by_id(&id),
            Some(ToastAction::Pull) => self.open_pull(),
            Some(ToastAction::ForcePush { target, tags }) => {
                self.review_force_push(target, tags);
            }
            Some(ToastAction::Update) => self.settings_state().invoke_show_update(),
            None => {}
        }
    }

    pub(super) fn filter_sidebar(&self, text: &str) {
        self.sidebar.filter(text);
        self.refresh();
    }

    pub(super) fn toggle_sidebar_row(&self, id: &str) {
        self.sidebar.toggle(id);
        self.refresh();
    }

    pub(super) fn sidebar_row_clicked(self: &Rc<Self>, id: &str) {
        match parse_target(id) {
            Some(SidebarTarget::View(view)) => {
                let tab = match view {
                    VIEW_CHANGES => WorkspaceTab::Changes,
                    VIEW_WORKTREES => WorkspaceTab::Worktrees,
                    VIEW_PULL_REQUESTS => WorkspaceTab::PullRequests,
                    VIEW_HISTORY => WorkspaceTab::History,
                    _ => return,
                };
                self.select_tab(tab);
            }
            Some(SidebarTarget::Stash(index)) => self.stashes.show_stash(index),
            Some(SidebarTarget::Tag(name)) => self.show_tag(name),
            Some(
                SidebarTarget::Folder(_) | SidebarTarget::Remote(_) | SidebarTarget::Section(_),
            ) => {
                self.toggle_sidebar_row(id);
            }
            Some(_) => self.workspace.window.set_sidebar_selected_id(id.into()),
            None => {}
        }
    }

    pub(super) fn sidebar_row_double_clicked(self: &Rc<Self>, id: &str) {
        match parse_target(id) {
            Some(SidebarTarget::Branch(full_ref) | SidebarTarget::RemoteBranch(full_ref)) => {
                self.branch_double_clicked(full_ref);
            }
            _ => tracing::debug!(id, "sidebar item double-clicked"),
        }
    }

    fn operation(&self) -> Operation {
        self.workspace
            .snapshot()
            .info
            .as_ref()
            .map_or(Operation::None, |info| info.operation)
    }
}
