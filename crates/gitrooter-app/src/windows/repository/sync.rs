mod choices;

use std::cell::RefCell;
use std::rc::Rc;

use gitrooter_git::{Head, HeadState, PushOptions, Remote};
use slint::{ComponentHandle, Model};

use crate::windows::repository::branches::string_model;
use crate::windows::repository::sync_target::{PushTarget, default_remote, push_target};
use crate::windows::repository::{Confirmation, RepositoryController, count};
use crate::{SyncDialog, SyncState};

use choices::{default_pull_branch, push_note, remote_branches};

const ALL_REMOTES: &str = "All remotes";

#[derive(Default)]
pub struct SyncDialogs {
    pull_head: RefCell<Option<HeadState>>,
}

impl RepositoryController {
    pub(super) fn bind_sync(self: &Rc<Self>) {
        let ui = self.sync_ui();
        let weak = Rc::downgrade(self);
        ui.on_remote_selected(move |index| {
            if let Some(controller) = weak.upgrade()
                && controller.sync_ui().get_dialog() == SyncDialog::Pull
            {
                controller.show_pull_branches(index);
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_branch_selected(move |_| {
            if let Some(controller) = weak.upgrade() {
                controller.push_branch_selected();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_accepted(move || {
            if let Some(controller) = weak.upgrade() {
                controller.sync_dialog_accepted();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_cancelled(move || {
            if let Some(controller) = weak.upgrade() {
                controller.close_sync_dialog();
            }
        });
    }

    pub fn open_fetch(self: &Rc<Self>) {
        let remotes = self.remote_list();
        if remotes.is_empty() {
            self.report_no_remote();
            return;
        }
        let ui = self.sync_ui();
        ui.set_remotes(string_model(
            std::iter::once(ALL_REMOTES).chain(remotes.iter().map(|remote| remote.name.as_str())),
        ));
        ui.set_remote_index(0);
        ui.set_prune(false);
        ui.set_dialog(SyncDialog::Fetch);
    }

    pub fn open_pull(self: &Rc<Self>) {
        let remotes = self.remote_list();
        if remotes.is_empty() {
            self.report_no_remote();
            return;
        }
        let Some(head) = self.expected_head() else {
            return;
        };
        *self.sync_dialogs.pull_head.borrow_mut() = Some(head);
        let index = default_remote(&remotes, self.snapshot().upstream()).unwrap_or(0);
        let ui = self.sync_ui();
        ui.set_remotes(string_model(
            remotes.iter().map(|remote| remote.name.as_str()),
        ));
        ui.set_remote_index(count(index));
        ui.set_current_branch(self.window.get_branch_label());
        ui.set_rebase(false);
        self.show_pull_branches(count(index));
        ui.set_dialog(SyncDialog::Pull);
    }

    pub fn open_push(self: &Rc<Self>, branch: Option<&str>) {
        let remotes = self.remote_list();
        if remotes.is_empty() {
            self.report_no_remote();
            return;
        }
        let (names, index) = {
            let snapshot = self.snapshot();
            let names: Vec<String> = snapshot
                .branches
                .iter()
                .flatten()
                .filter(|branch| branch.is_local)
                .map(|branch| branch.name.clone())
                .collect();
            let current = snapshot.current_branch().map(|branch| branch.name.as_str());
            let index = names
                .iter()
                .position(|name| Some(name.as_str()) == branch.or(current));
            (names, index.unwrap_or(0))
        };
        let ui = self.sync_ui();
        ui.set_remotes(string_model(
            remotes.iter().map(|remote| remote.name.as_str()),
        ));
        ui.set_branches(string_model(names.iter().map(String::as_str)));
        ui.set_branch_index(count(index));
        ui.set_force(false);
        ui.set_tags(false);
        self.push_branch_selected();
        ui.set_dialog(SyncDialog::Push);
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
        match target {
            Ok(target) => self.run_push(target, false, false),
            Err(error) => {
                self.toasts
                    .error("Push failed", &format!("Cannot push: {error}."), "");
            }
        }
    }

    fn show_pull_branches(&self, remote: i32) {
        let ui = self.sync_ui();
        let remote = string_at(&ui.get_remotes(), remote);
        let (choices, index) = {
            let snapshot = self.snapshot();
            let choices = remote_branches(
                &remote,
                snapshot.remotes.as_deref().unwrap_or_default(),
                snapshot.branches.as_deref().unwrap_or_default(),
            );
            let index = default_pull_branch(
                &self.window.get_branch_label(),
                snapshot.upstream(),
                &remote,
                &choices,
            );
            (choices, index)
        };
        ui.set_branches(string_model(choices.iter().map(String::as_str)));
        ui.set_branch_index(index.map_or(-1, count));
    }

    fn push_branch_selected(&self) {
        let ui = self.sync_ui();
        let name = string_at(&ui.get_branches(), ui.get_branch_index());
        let snapshot = self.snapshot();
        let branches = snapshot.branches.as_deref().unwrap_or_default();
        let remotes = snapshot.remotes.as_deref().unwrap_or_default();
        let note = branches
            .iter()
            .find(|branch| branch.is_local && branch.name == name)
            .map(push_note)
            .unwrap_or_default();
        ui.set_branch_note(note.into());
        if let Ok(target) = push_target(Some(&Head::Branch(name)), branches, remotes) {
            let index = remotes
                .iter()
                .position(|remote| remote.name == target.remote);
            ui.set_remote_index(count(index.unwrap_or(0)));
            ui.set_set_upstream(target.set_upstream);
        }
    }

    fn sync_dialog_accepted(self: &Rc<Self>) {
        let ui = self.sync_ui();
        let remote = string_at(&ui.get_remotes(), ui.get_remote_index());
        let branch = string_at(&ui.get_branches(), ui.get_branch_index());
        match ui.get_dialog() {
            SyncDialog::Fetch => {
                let remote = (ui.get_remote_index() > 0).then_some(remote);
                self.run_fetch(remote, ui.get_prune());
            }
            SyncDialog::Pull => self.run_pull(remote, branch, ui.get_rebase()),
            SyncDialog::Push => {
                let target = PushTarget {
                    remote,
                    branch,
                    set_upstream: ui.get_set_upstream(),
                };
                let tags = ui.get_tags();
                if ui.get_force() {
                    self.confirm_force_push(target, tags);
                } else {
                    self.run_push(target, false, tags);
                }
            }
            SyncDialog::None => {}
        }
    }

    fn confirm_force_push(self: &Rc<Self>, target: PushTarget, tags: bool) {
        let confirmation = Confirmation {
            title: format!("Force push {}?", target.branch),
            message: format!(
                "{} on {} is replaced with your local branch. Commits that exist only on the remote branch are lost.",
                target.branch, target.remote
            ),
            confirm_text: "Force push".to_owned(),
            danger: true,
        };
        self.confirm(confirmation, move |controller| {
            controller.run_push(target, true, tags);
        });
    }

    fn run_fetch(self: &Rc<Self>, remote: Option<String>, prune: bool) {
        self.close_sync_dialog();
        if self.window.get_fetch_running() {
            return;
        }
        self.window.set_fetch_running(true);
        let message = match &remote {
            Some(remote) => format!("{remote} is up to date."),
            None => "Every remote is up to date.".to_owned(),
        };
        self.run_git_action_then(
            "Fetch",
            move |action| {
                let _guard = action.network_guard();
                let credential = match &remote {
                    Some(remote) => action.credential_for_remote(remote),
                    None => action.credential().cloned(),
                };
                action.repository().fetch(
                    remote.as_deref(),
                    prune,
                    credential.as_ref(),
                    action.reporter(),
                )
            },
            move |controller, result| {
                controller.window.set_fetch_running(false);
                if result.is_ok() {
                    controller.toasts.success("Fetched", &message);
                }
            },
        );
    }

    fn run_pull(self: &Rc<Self>, remote: String, branch: String, rebase: bool) {
        self.close_sync_dialog();
        if self.window.get_pull_running() {
            return;
        }
        let Some(head) = self.sync_dialogs.pull_head.borrow_mut().take() else {
            return;
        };
        self.window.set_pull_running(true);
        let message = format!("{head} has the latest commits of {remote}/{branch}.");
        self.run_git_action_then(
            "Pull",
            move |action| {
                let repository = action.repository();
                let commit = {
                    let _guard = action.network_guard();
                    let credential = action.credential_for_remote(&remote);
                    repository.fetch_branch(
                        &remote,
                        &branch,
                        credential.as_ref(),
                        action.reporter(),
                    )?
                };
                action.take_turn();
                repository.expect_head(&head)?;
                repository.integrate_fetched(&remote, &branch, &commit, rebase)
            },
            move |controller, result| {
                controller.window.set_pull_running(false);
                if result.is_ok() {
                    controller.toasts.success("Pulled", &message);
                }
            },
        );
    }

    fn run_push(self: &Rc<Self>, target: PushTarget, force: bool, tags: bool) {
        self.close_sync_dialog();
        if self.window.get_push_running() {
            return;
        }
        self.window.set_push_running(true);
        let message = format!("Pushed {} to {}.", target.branch, target.remote);
        self.run_git_action_then(
            "Push",
            move |action| {
                let _guard = action.network_guard();
                let credential = action.credential_for_remote(&target.remote);
                let options = PushOptions {
                    set_upstream: target.set_upstream,
                    force_with_lease: force,
                    tags,
                };
                action.repository().push_with(
                    &target.remote,
                    &target.branch,
                    options,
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

    fn close_sync_dialog(&self) {
        self.sync_ui().set_dialog(SyncDialog::None);
    }

    fn sync_ui(&self) -> SyncState<'_> {
        self.window.global::<SyncState>()
    }

    fn remote_list(&self) -> Vec<Remote> {
        self.snapshot().remotes.clone().unwrap_or_default()
    }

    fn report_no_remote(&self) {
        self.toasts.info(
            "No remote",
            "This repository has no remote to exchange commits with.",
        );
    }
}

fn string_at(items: &slint::ModelRc<slint::SharedString>, index: i32) -> String {
    usize::try_from(index)
        .ok()
        .and_then(|index| items.row_data(index))
        .unwrap_or_default()
        .to_string()
}
