use std::rc::Rc;

use gitrooter_git::Operation;
use slint::ComponentHandle;
use slint::platform::WindowEvent;

use crate::windows::repository::sidebar::{
    SidebarTarget, VIEW_CHANGES, VIEW_HISTORY, VIEW_WORKTREES, parse_target,
};
use crate::windows::repository::sync_target::{pull_remote, push_target};
use crate::windows::repository::system_open::{open_folder, open_terminal};
use crate::windows::repository::title::{head_label, operation_label};
use crate::windows::repository::{Confirmation, RepositoryController, ToastAction};
use crate::{RepositoryDialog, WorkspaceTab};

const NO_FILES: &[&str] = &[];

impl RepositoryController {
    pub fn fetch(self: &Rc<Self>) {
        if self.window.get_fetch_running() {
            return;
        }
        self.window.set_fetch_running(true);
        self.run_git_action_then(
            "Fetch",
            |action| {
                let _guard = action.network_guard();
                action
                    .repository()
                    .fetch(None, false, action.credential(), action.reporter())
            },
            |controller, result| {
                controller.window.set_fetch_running(false);
                if result.is_ok() {
                    controller
                        .toasts
                        .success("Fetched", "Every remote is up to date.");
                }
            },
        );
    }

    pub fn pull(self: &Rc<Self>) {
        if self.window.get_pull_running() {
            return;
        }
        let branch = self.window.get_branch_label().to_string();
        let remote = {
            let snapshot = self.snapshot();
            pull_remote(
                snapshot.upstream(),
                snapshot.remotes.as_deref().unwrap_or_default(),
            )
        };
        self.window.set_pull_running(true);
        self.run_git_action_then(
            "Pull",
            move |action| {
                let _guard = action.network_guard();
                let credential = match &remote {
                    Some(remote) => action.credential_for_remote(remote),
                    None => action.credential().cloned(),
                };
                action
                    .repository()
                    .pull(false, credential.as_ref(), action.reporter())
            },
            move |controller, result| {
                controller.window.set_pull_running(false);
                if result.is_ok() {
                    controller
                        .toasts
                        .success("Pulled", &format!("{branch} is up to date."));
                }
            },
        );
    }

    pub fn push(self: &Rc<Self>) {
        if self.window.get_push_running() {
            return;
        }
        let target = {
            let snapshot = self.snapshot();
            push_target(
                snapshot.info.as_ref().map(|info| &info.head),
                snapshot.branches.as_deref().unwrap_or_default(),
                snapshot.remotes.as_deref().unwrap_or_default(),
            )
        };
        let target = match target {
            Ok(target) => target,
            Err(error) => {
                self.toasts
                    .error("Push failed", &format!("Cannot push: {error}."), "");
                return;
            }
        };
        self.window.set_push_running(true);
        let message = format!("Pushed {} to {}.", target.branch, target.remote);
        self.run_git_action_then(
            "Push",
            move |action| {
                let _guard = action.network_guard();
                let credential = action.credential_for_remote(&target.remote);
                action.repository().push(
                    &target.remote,
                    &target.branch,
                    target.set_upstream,
                    false,
                    credential.as_ref(),
                    action.reporter(),
                )
            },
            move |controller, result| {
                controller.window.set_push_running(false);
                if result.is_ok() {
                    controller.toasts.success("Pushed", &message);
                }
            },
        );
    }

    pub fn open_create_branch(self: &Rc<Self>) {
        let start = self
            .snapshot()
            .info
            .as_ref()
            .map(|info| head_label(&info.head))
            .unwrap_or_else(|| "HEAD".to_owned());
        self.window.set_branch_start_point(start.into());
        self.open_dialog(RepositoryDialog::CreateBranch);
    }

    pub fn create_branch(self: &Rc<Self>, name: String, checkout: bool) {
        if name.is_empty() || self.window.get_dialog_busy() {
            return;
        }
        self.window.set_dialog_busy(true);
        let created = name.clone();
        self.run_git_action_then(
            "Create branch",
            move |action| action.repository().create_branch(&name, None, checkout),
            move |controller, result| {
                controller.window.set_dialog_busy(false);
                if result.is_ok() {
                    controller.close_dialog();
                    let message = if checkout {
                        format!("{created} is now checked out.")
                    } else {
                        format!("{created} was created.")
                    };
                    controller.toasts.success("Branch created", &message);
                }
            },
        );
    }

    pub fn open_stash(self: &Rc<Self>) {
        let clean = self
            .snapshot()
            .status
            .as_ref()
            .is_some_and(|status| status.files.is_empty());
        if clean {
            self.toasts
                .info("Nothing to stash", "There are no local changes.");
            return;
        }
        self.open_dialog(RepositoryDialog::Stash);
    }

    pub fn stash(self: &Rc<Self>, message: String, include_untracked: bool) {
        if self.window.get_dialog_busy() {
            return;
        }
        self.window.set_dialog_busy(true);
        self.run_git_action_then(
            "Stash",
            move |action| {
                let message = (!message.is_empty()).then_some(message.as_str());
                action
                    .repository()
                    .stash_push(message, include_untracked, false, NO_FILES)
            },
            |controller, result| {
                controller.window.set_dialog_busy(false);
                if result.is_ok() {
                    controller.close_dialog();
                    controller
                        .toasts
                        .success("Changes stashed", "The working copy is clean again.");
                }
            },
        );
    }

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
        let label = self.operation_name();
        self.window.set_operation_busy(true);
        self.run_git_action_then(
            format!("Continue {}", label.to_lowercase()),
            |action| action.repository().continue_operation(),
            move |controller, result| {
                controller.window.set_operation_busy(false);
                if result.is_ok() {
                    controller
                        .toasts
                        .success(&format!("{label} completed"), "The operation finished.");
                }
            },
        );
    }

    pub fn abort_operation(self: &Rc<Self>) {
        let label = self.operation_name();
        let lower = label.to_lowercase();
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
                |action| action.repository().abort_operation(),
                move |controller, result| {
                    controller.window.set_operation_busy(false);
                    if result.is_ok() {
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

    pub(super) fn toast_action(self: &Rc<Self>, id: i32) {
        if let Some(ToastAction::SignIn) = self.toasts.action(id) {
            self.show_launcher();
        }
    }

    pub(super) fn filter_sidebar(&self, text: &str) {
        self.sidebar.borrow_mut().filter = text.to_owned();
        self.refresh();
    }

    pub(super) fn toggle_sidebar_row(&self, id: &str) {
        self.sidebar.borrow_mut().toggle(id);
        self.refresh();
    }

    pub(super) fn sidebar_row_clicked(self: &Rc<Self>, id: &str) {
        match parse_target(id) {
            Some(SidebarTarget::View(view)) => {
                let tab = match view {
                    VIEW_CHANGES => WorkspaceTab::Changes,
                    VIEW_WORKTREES => WorkspaceTab::Worktrees,
                    VIEW_HISTORY => WorkspaceTab::History,
                    _ => return,
                };
                self.select_tab(tab);
            }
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
        tracing::debug!(id, "sidebar item double-clicked");
    }

    pub(super) fn sidebar_context_requested(self: &Rc<Self>, id: &str, x: f32, y: f32) {
        tracing::debug!(id, x, y, "sidebar context menu requested");
    }

    fn operation_name(&self) -> String {
        let operation = self
            .snapshot()
            .info
            .as_ref()
            .map_or(Operation::None, |info| info.operation);
        operation_label(operation).to_owned()
    }

    fn open_dialog(&self, dialog: RepositoryDialog) {
        self.window.set_dialog_busy(false);
        self.window.set_dialog(dialog);
    }

    fn close_dialog(&self) {
        self.window.set_dialog(RepositoryDialog::None);
    }
}
