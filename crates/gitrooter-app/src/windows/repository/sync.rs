mod choices;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::{Error, ForcePush, Head, HeadState, Lease, PushOptions, Remote};
use slint::{ComponentHandle, Model};

use crate::model_index::count;
use crate::windows::repository::branches::string_model;
use crate::windows::repository::sync_target::{PushTarget, default_remote, push_target};
use crate::windows::repository::{Confirmation, RepositoryController};
use crate::windows::toasts::ToastAction;
use crate::{SyncDialog, SyncState};

use choices::{
    behind_message, default_pull_branch, force_confirmation, force_note, is_behind, push_note,
    remote_branches,
};

const ALL_REMOTES: &str = "All remotes";

const COMPARING: &str = "Counting the commits a force push would drop…";
const NOT_COMPARED: &str =
    "The branch could not be compared with the remote, so it cannot be force pushed.";

#[derive(Default)]
pub struct SyncDialogs {
    pull_head: RefCell<Option<HeadState>>,
    force_push: RefCell<Option<ForcePush>>,
    force_request: Cell<u64>,
    pushes: Cell<usize>,
}

impl RepositoryController {
    pub(super) fn bind_sync(self: &Rc<Self>) {
        let ui = self.sync_ui();
        let weak = Rc::downgrade(self);
        ui.on_remote_selected(move |index| {
            if let Some(controller) = weak.upgrade() {
                match controller.sync_ui().get_dialog() {
                    SyncDialog::Pull => controller.show_pull_branches(index),
                    SyncDialog::Push => controller.load_force_push(),
                    SyncDialog::Fetch | SyncDialog::None => {}
                }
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
        let Some(head) = self.workspace.expected_head() else {
            return;
        };
        *self.sync_dialogs.pull_head.borrow_mut() = Some(head);
        let index = default_remote(&remotes, self.workspace.snapshot().upstream()).unwrap_or(0);
        let ui = self.sync_ui();
        ui.set_remotes(string_model(
            remotes.iter().map(|remote| remote.name.as_str()),
        ));
        ui.set_remote_index(count(index));
        ui.set_current_branch(self.workspace.window.get_branch_label());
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
            let snapshot = self.workspace.snapshot();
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

    pub fn push_branch(self: &Rc<Self>, branch: Option<String>) {
        let target = {
            let snapshot = self.workspace.snapshot();
            push_target(
                branch.map(Head::Branch).as_ref(),
                snapshot.branches.as_deref().unwrap_or_default(),
                snapshot.remotes.as_deref().unwrap_or_default(),
            )
        };
        match target {
            Ok(target) => self.run_push(target, None, false),
            Err(error) => {
                self.workspace
                    .toasts
                    .error("Push failed", &format!("Cannot push: {error}."), "");
            }
        }
    }

    fn show_pull_branches(&self, remote: i32) {
        let ui = self.sync_ui();
        let remote = string_at(&ui.get_remotes(), remote);
        let (choices, index) = {
            let snapshot = self.workspace.snapshot();
            let choices = remote_branches(
                &remote,
                snapshot.remotes.as_deref().unwrap_or_default(),
                snapshot.branches.as_deref().unwrap_or_default(),
            );
            let index = default_pull_branch(
                &self.workspace.window.get_branch_label(),
                snapshot.upstream(),
                &remote,
                &choices,
            );
            (choices, index)
        };
        ui.set_branches(string_model(choices.iter().map(String::as_str)));
        ui.set_branch_index(index.map_or(-1, count));
    }

    fn push_branch_selected(self: &Rc<Self>) {
        let ui = self.sync_ui();
        let name = string_at(&ui.get_branches(), ui.get_branch_index());
        let snapshot = self.workspace.snapshot();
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
        drop(snapshot);
        self.load_force_push();
    }

    fn load_force_push(self: &Rc<Self>) {
        let ui = self.sync_ui();
        let remote = string_at(&ui.get_remotes(), ui.get_remote_index());
        let branch = string_at(&ui.get_branches(), ui.get_branch_index());
        self.sync_dialogs.force_push.borrow_mut().take();
        let request = self.sync_dialogs.force_request.get() + 1;
        self.sync_dialogs.force_request.set(request);
        ui.set_force_ready(false);
        ui.set_force_drops(0);
        ui.set_force_note(COMPARING.into());
        if branch.is_empty() {
            return;
        }
        let repository = Arc::clone(&self.workspace.repository);
        let weak = Rc::downgrade(self);
        self.workspace.spawn(
            move || {
                let push = repository.force_push(&remote, &branch);
                (remote, branch, push)
            },
            move |(remote, branch, push)| {
                if let Some(controller) = weak.upgrade()
                    && controller.sync_dialogs.force_request.get() == request
                {
                    controller.force_push_loaded(&remote, &branch, push);
                }
            },
        );
    }

    fn force_push_loaded(
        &self,
        remote: &str,
        branch: &str,
        push: gitrooter_git::Result<ForcePush>,
    ) {
        let ui = self.sync_ui();
        match push {
            Ok(push) => {
                ui.set_force_note(force_note(&push, remote, branch).into());
                ui.set_force_drops(count(push.dropped));
                ui.set_force_ready(true);
                *self.sync_dialogs.force_push.borrow_mut() = Some(push);
            }
            Err(error) => {
                tracing::warn!(%error, "could not compare the branch with the remote");
                ui.set_force_note(NOT_COMPARED.into());
            }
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
                    let push = self.sync_dialogs.force_push.borrow().clone();
                    if let Some(push) = push {
                        self.confirm_force_push(target, push, tags);
                    }
                } else {
                    self.run_push(target, None, tags);
                }
            }
            SyncDialog::None => {}
        }
    }

    fn confirm_force_push(self: &Rc<Self>, target: PushTarget, push: ForcePush, tags: bool) {
        let confirmation = Confirmation {
            title: format!("Force push {}?", target.branch),
            message: force_confirmation(&push, &target.remote, &target.branch),
            confirm_text: "Force push".to_owned(),
            danger: true,
        };
        self.confirm(confirmation, move |controller| {
            controller.run_push(target, Some(push.lease), tags);
        });
    }

    fn reopen_force_push(self: &Rc<Self>, target: &PushTarget, tags: bool) {
        self.open_push(Some(&target.branch));
        let ui = self.sync_ui();
        let remote = ui
            .get_remotes()
            .iter()
            .position(|remote| remote == target.remote.as_str());
        if let Some(remote) = remote {
            ui.set_remote_index(count(remote));
        }
        ui.set_set_upstream(target.set_upstream);
        ui.set_tags(tags);
        ui.set_force(true);
        self.load_force_push();
    }

    fn run_fetch(self: &Rc<Self>, remote: Option<String>, prune: bool) {
        self.close_sync_dialog();
        if self.workspace.window.get_fetch_running() {
            return;
        }
        self.workspace.window.set_fetch_running(true);
        let message = match &remote {
            Some(remote) => format!("{remote} is up to date."),
            None => "Every remote is up to date.".to_owned(),
        };
        self.run_git_action_then(
            "Fetch",
            move |action| {
                let _guard = action.network_guard()?;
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
                controller.workspace.window.set_fetch_running(false);
                if result.is_ok() {
                    controller.workspace.toasts.success("Fetched", &message);
                }
            },
        );
    }

    fn run_pull(self: &Rc<Self>, remote: String, branch: String, rebase: bool) {
        self.close_sync_dialog();
        if self.workspace.window.get_pull_running() {
            return;
        }
        let Some(head) = self.sync_dialogs.pull_head.borrow_mut().take() else {
            return;
        };
        self.workspace.window.set_pull_running(true);
        let message = format!("{head} has the latest commits of {remote}/{branch}.");
        self.run_git_action_then(
            "Pull",
            move |action| {
                let repository = action.repository();
                let commit = {
                    let _guard = action.network_guard()?;
                    let credential = action.credential_for_remote(&remote);
                    repository.fetch_branch(
                        &remote,
                        &branch,
                        credential.as_ref(),
                        action.reporter(),
                    )?
                };
                action.take_turn()?;
                repository.expect_head(&head)?;
                repository.integrate_fetched(&remote, &branch, &commit, rebase)
            },
            move |controller, result| {
                controller.workspace.window.set_pull_running(false);
                if result.is_ok() {
                    controller.workspace.toasts.success("Pulled", &message);
                }
            },
        );
    }

    fn run_push(self: &Rc<Self>, target: PushTarget, force: Option<Lease>, tags: bool) {
        self.close_sync_dialog();
        self.push_started();
        let message = format!("Pushed {} to {}.", target.branch, target.remote);
        let pushed = target.clone();
        self.run_git_action_filtered(
            "Push",
            move |action| {
                let _guard = action.network_guard()?;
                let credential = action.credential_for_remote(&target.remote);
                let options = PushOptions {
                    set_upstream: target.set_upstream,
                    force,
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
            |error| !is_behind(error),
            move |controller, result| {
                controller.push_finished();
                match result {
                    Ok(()) => controller.workspace.toasts.success("Pushed", &message),
                    Err(Error::RefMoved { .. }) => controller.reopen_force_push(&pushed, tags),
                    Err(error) if is_behind(&error) => controller.report_behind(pushed, tags),
                    Err(_) => {}
                }
            },
        );
    }

    fn report_behind(self: &Rc<Self>, target: PushTarget, tags: bool) {
        let current = self
            .workspace
            .snapshot()
            .current_branch()
            .is_some_and(|branch| branch.name == target.branch);
        let message = behind_message(&target, current);
        let mut actions = vec![ToastAction::ForcePush { target, tags }];
        if current {
            actions.insert(0, ToastAction::Pull);
        }
        self.workspace
            .toasts
            .error_with_actions("Push failed", &message, actions);
        self.workspace.toasts.mark_newest_as_report_of("Push");
    }

    pub(super) fn review_force_push(self: &Rc<Self>, target: PushTarget, tags: bool) {
        if self.workspace.window.get_fetch_running() {
            self.reopen_force_push(&target, tags);
            return;
        }
        self.workspace.window.set_fetch_running(true);
        let remote = target.remote.clone();
        self.run_git_action_then(
            "Fetch",
            move |action| {
                let _guard = action.network_guard()?;
                let credential = action.credential_for_remote(&remote);
                action.repository().fetch(
                    Some(&remote),
                    false,
                    credential.as_ref(),
                    action.reporter(),
                )
            },
            move |controller, result| {
                controller.workspace.window.set_fetch_running(false);
                if result.is_ok() {
                    controller.reopen_force_push(&target, tags);
                }
            },
        );
    }

    fn push_started(&self) {
        let pushes = self.sync_dialogs.pushes.get() + 1;
        self.sync_dialogs.pushes.set(pushes);
        self.workspace.window.set_push_running(true);
    }

    fn push_finished(&self) {
        let pushes = self.sync_dialogs.pushes.get().saturating_sub(1);
        self.sync_dialogs.pushes.set(pushes);
        self.workspace.window.set_push_running(pushes > 0);
    }

    fn close_sync_dialog(&self) {
        self.sync_ui().set_dialog(SyncDialog::None);
    }

    fn sync_ui(&self) -> SyncState<'_> {
        self.workspace.window.global::<SyncState>()
    }

    fn remote_list(&self) -> Vec<Remote> {
        self.workspace
            .snapshot()
            .remotes
            .clone()
            .unwrap_or_default()
    }

    fn report_no_remote(&self) {
        if self.workspace.snapshot().remotes.is_none() {
            self.workspace.toasts.info(
                "Remotes are not loaded",
                "The remotes of this repository could not be read yet. Try again in a moment.",
            );
            return;
        }
        self.workspace.toasts.info(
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
