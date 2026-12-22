use std::path::Path;
use std::rc::Rc;

use gitrooter_git::Operation;
use slint::ComponentHandle;
use slint::platform::WindowEvent;

use crate::windows::repository::sidebar::{
    SidebarTarget, VIEW_CHANGES, VIEW_HISTORY, VIEW_PULL_REQUESTS, VIEW_WORKTREES, parse_target,
};
use crate::windows::repository::title::operation_label;
use crate::windows::repository::{Confirmation, RepositoryController};
use crate::windows::system_open::{Opened, open_file, open_folder, open_terminal};
use crate::windows::toasts::ToastAction;
use crate::{RepositoryDialog, WorkspaceTab};

impl RepositoryController {
    pub fn open_terminal(self: &Rc<Self>) {
        let path = self.work_dir();
        if let Err(error) = open_terminal(&path) {
            self.toasts
                .error("Could not open a terminal", &error.to_string(), "");
        }
    }

    pub fn open_folder(self: &Rc<Self>) {
        let path = self.work_dir();
        if let Err(error) = open_folder(&path) {
            self.toasts
                .error("Could not open the folder", &error.to_string(), "");
        }
    }

    pub fn open_diff_file(&self, folder: &Path, file: Option<String>) {
        let Some(file) = file else {
            return;
        };
        let path = folder.join(file);
        if !path.exists() {
            self.toasts.info(
                "File not found",
                "The file no longer exists in the working copy.",
            );
            return;
        }
        self.open_file(&path);
    }

    pub fn open_file(&self, path: &Path) {
        match open_file(path) {
            Ok(Opened::File) => {}
            Ok(Opened::Folder) => self.toasts.info(
                "Shown in its folder",
                "Opening this file would run it, so GitRooter only shows where it is.",
            ),
            Err(error) => {
                self.toasts
                    .error("Could not open the file", &error.to_string(), "");
            }
        }
    }

    pub fn show_launcher(self: &Rc<Self>) {
        let opened = match self.context() {
            Some(context) => context.open_launcher(),
            None => return,
        };
        if let Err(error) = opened {
            self.toasts
                .error("Could not open the launcher", &error.to_string(), "");
        }
    }

    fn show_update(self: &Rc<Self>) {
        let opened = match self.context() {
            Some(context) => context.open_update(),
            None => return,
        };
        if let Err(error) = opened {
            self.toasts
                .error("Could not open the launcher", &error.to_string(), "");
        }
    }

    pub fn open_settings(self: &Rc<Self>) {
        let opened = match self.context() {
            Some(context) => context.open_settings(),
            None => return,
        };
        if let Err(error) = opened {
            self.toasts
                .error("Could not open the settings", &error.to_string(), "");
        }
    }

    pub fn close_window(&self) {
        self.window
            .window()
            .dispatch_event(WindowEvent::CloseRequested);
    }

    pub fn continue_operation(self: &Rc<Self>) {
        let operation = self.operation();
        let label = operation_label(operation);
        let Some(head) = self.expected_head() else {
            return;
        };
        self.window.set_operation_busy(true);
        self.run_git_action_then(
            format!("Continue {}", label.to_lowercase()),
            move |action| {
                let repository = action.repository();
                repository.expect_operation(operation)?;
                repository.expect_head(&head)?;
                repository.continue_operation()
            },
            move |controller, result| {
                controller.window.set_operation_busy(false);
                if result.is_ok() {
                    controller.dismiss_operation_reports(label);
                    controller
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
        let Some(head) = self.expected_head() else {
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
            controller.window.set_operation_busy(true);
            controller.run_git_action_then(
                "Skip commit",
                move |action| {
                    let repository = action.repository();
                    repository.expect_operation(operation)?;
                    repository.expect_head(&head)?;
                    repository.skip_commit()
                },
                move |controller, result| {
                    controller.window.set_operation_busy(false);
                    if result.is_ok() {
                        controller.dismiss_operation_reports(label);
                        controller
                            .toasts
                            .success("Commit skipped", &format!("The {lower} finished."));
                    }
                },
            );
        });
    }

    fn dismiss_operation_reports(&self, label: &str) {
        self.toasts.dismiss_reports_of(label);
        self.toasts
            .dismiss_reports_of(&format!("Continue {}", label.to_lowercase()));
    }

    pub fn abort_operation(self: &Rc<Self>) {
        let operation = self.operation();
        let label = operation_label(operation);
        let lower = label.to_lowercase();
        let Some(head) = self.expected_head() else {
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
            controller.window.set_operation_busy(true);
            controller.run_git_action_then(
                format!("Abort {lower}"),
                move |action| {
                    let repository = action.repository();
                    repository.expect_operation(operation)?;
                    repository.expect_head(&head)?;
                    repository.abort_operation()
                },
                move |controller, result| {
                    controller.window.set_operation_busy(false);
                    if result.is_ok() {
                        controller.dismiss_operation_reports(label);
                        controller.toasts.info(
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
            "launcher" => self.show_launcher(),
            "settings" => self.open_settings(),
            "close" => self.close_window(),
            other => tracing::debug!(id = other, "unknown menu entry"),
        }
    }

    pub(super) fn confirm_accepted(self: &Rc<Self>) {
        let confirmed = self.confirmed.borrow_mut().take();
        self.close_dialog();
        if let Some(confirmed) = confirmed {
            confirmed(self);
        }
    }

    pub(super) fn dialog_cancelled(self: &Rc<Self>) {
        if self.window.get_dialog_busy() {
            return;
        }
        self.confirmed.borrow_mut().take();
        self.close_dialog();
    }

    pub(super) fn toast_action(self: &Rc<Self>, id: i32, index: usize) {
        match self.toasts.action(id, index) {
            Some(ToastAction::SignIn) => self.show_launcher(),
            Some(ToastAction::ShowWorktree(path)) => self.show_worktree(&path),
            Some(ToastAction::ShowStash(id)) => self.show_stash_by_id(&id),
            Some(ToastAction::Pull) => self.open_pull(),
            Some(ToastAction::ForcePush { target, tags }) => {
                self.review_force_push(target, tags);
            }
            Some(ToastAction::Update) => self.show_update(),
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
            Some(SidebarTarget::Stash(index)) => self.show_stash(index),
            Some(SidebarTarget::Tag(name)) => self.show_tag(name),
            Some(
                SidebarTarget::Folder(_) | SidebarTarget::Remote(_) | SidebarTarget::Section(_),
            ) => {
                self.toggle_sidebar_row(id);
            }
            Some(_) => self.window.set_sidebar_selected_id(id.into()),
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
        self.snapshot()
            .info
            .as_ref()
            .map_or(Operation::None, |info| info.operation)
    }

    pub(super) fn open_dialog(&self, dialog: RepositoryDialog) {
        self.window.set_dialog_busy(false);
        self.window.set_dialog(dialog);
    }

    pub(super) fn close_dialog(&self) {
        self.window.set_dialog(RepositoryDialog::None);
    }
}
