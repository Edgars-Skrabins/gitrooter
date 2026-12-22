use std::rc::Rc;

use gitrooter_git::{
    BRANCH_PREFIX, CommitId, Error, HeadState, PushOptions, REMOTE_PREFIX, Switched, short_ref_name,
};

use crate::WorkspaceTab;
use crate::windows::repository::RepositoryController;
use crate::windows::repository::branches::checkout::{
    CheckoutPlan, NextStep, conflict_message, next_step,
};
use crate::windows::repository::branches::delete::MergeState;
use crate::windows::repository::branches::{CheckoutTarget, Deletion, head_name};
use crate::windows::repository::sync_target::RemoteBranch;
use crate::windows::toasts::ToastAction;

impl RepositoryController {
    pub(super) fn run_create(self: &Rc<Self>, name: String, start: Option<String>) {
        self.branches_ui().set_busy(true);
        let opened = self.branch_dialogs.opened.get();
        let message = format!("{name} was created.");
        self.run_git_action_then(
            "Create branch",
            move |action| {
                action
                    .repository()
                    .create_branch(&name, start.as_deref(), false)
            },
            move |controller, result| {
                controller.settle_branch_dialog(opened, result.is_ok());
                if result.is_ok() {
                    controller
                        .workspace
                        .toasts
                        .success("Branch created", &message);
                }
            },
        );
    }

    pub(super) fn run_checkout(self: &Rc<Self>, target: CheckoutTarget, plan: CheckoutPlan) {
        let ui = self.branches_ui();
        if ui.get_busy() {
            return;
        }
        ui.set_busy(true);
        let opened = self.branch_dialogs.opened.get();
        let work = target.clone();
        self.run_git_action_filtered(
            "Check out",
            move |action| plan.run(action.repository(), &work),
            move |error| plan.reports(error),
            move |controller, result| {
                let next = next_step(plan, &result);
                let shown = controller.settle_branch_dialog(opened, next != NextStep::KeepDialog);
                match (next, result) {
                    (NextStep::Finish, Ok(checkout)) => {
                        let (title, mut message) = target.success();
                        if checkout.stashed {
                            message.push_str(" Your changes are in the newest stash.");
                        }
                        controller.workspace.toasts.success(title, &message);
                    }
                    (NextStep::Resolve, Ok(checkout)) => {
                        controller.report_checkout_conflicts(&target, &checkout.switched);
                    }
                    (NextStep::Ask, _) if shown => controller.open_checkout_changes(target),
                    (NextStep::Ask, Err(error)) => {
                        controller.workspace.report_failure("Check out", &error)
                    }
                    _ => {}
                }
            },
        );
    }

    fn report_checkout_conflicts(self: &Rc<Self>, target: &CheckoutTarget, switched: &Switched) {
        self.select_tab(WorkspaceTab::Changes);
        let title = "Checked out with conflicts";
        let message = conflict_message(target.name(), switched);
        let details = switched.conflicts.join("\n");
        match &switched.autostash {
            Some(stash) => self.workspace.toasts.error_with_action(
                title,
                &message,
                &details,
                ToastAction::ShowStash(stash.id.clone()),
            ),
            None => self.workspace.toasts.error(title, &message, &details),
        }
    }

    pub(super) fn run_merge(self: &Rc<Self>, source: String, head: HeadState, no_ff: bool) {
        self.branches_ui().set_busy(true);
        let opened = self.branch_dialogs.opened.get();
        let message = format!(
            "{} was merged into {}.",
            short_ref_name(&source),
            head_name(&head)
        );
        self.run_git_action_then(
            "Merge",
            move |action| {
                let repository = action.repository();
                repository.expect_head(&head)?;
                repository.merge(&source, no_ff)
            },
            move |controller, result| {
                controller.settle_branch_dialog(opened, true);
                if result.is_ok() {
                    controller.workspace.toasts.success("Merged", &message);
                }
            },
        );
    }

    pub(super) fn run_rebase(self: &Rc<Self>, onto: String, head: HeadState) {
        self.branches_ui().set_busy(true);
        let opened = self.branch_dialogs.opened.get();
        let message = format!(
            "{} now sits on top of {}.",
            head_name(&head),
            short_ref_name(&onto)
        );
        self.run_git_action_then(
            "Rebase",
            move |action| {
                let repository = action.repository();
                repository.expect_head(&head)?;
                repository.rebase(&onto)
            },
            move |controller, result| {
                controller.settle_branch_dialog(opened, true);
                if result.is_ok() {
                    controller.workspace.toasts.success("Rebased", &message);
                }
            },
        );
    }

    pub(super) fn run_delete(self: &Rc<Self>, deletion: Deletion, force: bool) {
        self.branches_ui().set_busy(true);
        let opened = self.branch_dialogs.opened.get();
        let Deletion {
            branch,
            tip,
            upstream,
            remote,
        } = deletion;
        let deletes_remote = remote.is_some();
        let deleted = branch.clone();
        self.run_git_action_then(
            "Delete branch",
            move |action| {
                let repository = action.repository();
                let state = MergeState::load(repository, &tip, upstream.as_deref())?;
                if state.at_risk(deletes_remote) && !force {
                    return Ok(false);
                }
                match repository.delete_branch(&branch, &tip) {
                    Err(Error::RefMoved {
                        actual: Some(_), ..
                    }) => Ok(false),
                    result => result.map(|()| true),
                }
            },
            move |controller, result| {
                let shown = controller.settle_branch_dialog(opened, result.is_ok());
                match result {
                    Ok(true) => {
                        controller.workspace
                            .toasts
                            .success("Branch deleted", &format!("{deleted} was deleted."));
                        if let Some((remote, tip)) = remote {
                            controller.run_delete_remote(remote, tip);
                        }
                    }
                    Ok(false) => {
                        controller.workspace.toasts.warning(
                            "Branch not deleted",
                            &format!(
                                "{deleted} or the current branch changed while the dialog was open. Check it again."
                            ),
                            "",
                        );
                        if shown {
                            controller.open_delete_branch(&deleted);
                        }
                    }
                    Err(_) => {}
                }
            },
        );
    }

    pub(super) fn run_delete_remote(self: &Rc<Self>, target: RemoteBranch, tip: CommitId) {
        let RemoteBranch { remote, branch } = target;
        let message = format!("{branch} was deleted from {remote}.");
        self.run_git_action_then(
            "Delete remote branch",
            move |action| {
                let _guard = action.network_guard()?;
                let credential = action.credential_for_remote(&remote);
                action.repository().delete_remote_branch(
                    &remote,
                    &branch,
                    &tip,
                    credential.as_ref(),
                )
            },
            move |controller, result| {
                if result.is_ok() {
                    controller
                        .workspace
                        .toasts
                        .success("Remote branch deleted", &message);
                }
            },
        );
    }

    pub(super) fn run_rename(
        self: &Rc<Self>,
        branch: String,
        name: String,
        remote: Option<RemoteBranch>,
    ) {
        self.branches_ui().set_busy(true);
        let opened = self.branch_dialogs.opened.get();
        let message = format!("{branch} is now {name}.");
        let renamed = name.clone();
        self.run_git_action_then(
            "Rename branch",
            move |action| action.repository().rename_branch(&branch, &name),
            move |controller, result| {
                controller.settle_branch_dialog(opened, result.is_ok());
                if result.is_err() {
                    return;
                }
                controller
                    .workspace
                    .toasts
                    .success("Branch renamed", &message);
                if let Some(remote) = remote {
                    controller.run_rename_remote(remote, renamed);
                }
            },
        );
    }

    fn run_rename_remote(self: &Rc<Self>, old: RemoteBranch, name: String) {
        let message = format!("{} is now {name} on {}.", old.branch, old.remote);
        self.run_git_action_then(
            "Rename remote branch",
            move |action| {
                let _guard = action.network_guard()?;
                let repository = action.repository();
                let credential = action.credential_for_remote(&old.remote);
                repository.fetch(
                    Some(&old.remote),
                    false,
                    credential.as_ref(),
                    action.reporter(),
                )?;
                let tracking = format!("{REMOTE_PREFIX}{}", old.name());
                let tip = repository.ref_target(&tracking)?;
                if let Some(tip) = &tip
                    && !repository.is_merged(tip.as_str(), &format!("{BRANCH_PREFIX}{name}"))?
                {
                    return Err(Error::Rejected {
                        reason: format!("{} has commits that {name} does not have", old.name()),
                    });
                }
                let options = PushOptions {
                    set_upstream: true,
                    ..PushOptions::default()
                };
                repository.push_with(
                    &old.remote,
                    &name,
                    options,
                    credential.as_ref(),
                    action.reporter(),
                )?;
                match tip {
                    Some(tip) => repository.delete_remote_branch(
                        &old.remote,
                        &old.branch,
                        &tip,
                        credential.as_ref(),
                    ),
                    None => Ok(()),
                }
            },
            move |controller, result| {
                if result.is_ok() {
                    controller
                        .workspace
                        .toasts
                        .success("Remote branch renamed", &message);
                }
            },
        );
    }

    pub(super) fn run_set_upstream(self: &Rc<Self>, branch: String, upstream: Option<String>) {
        let unchanged = self
            .local_branch(&branch)
            .is_some_and(|current| current.upstream == upstream);
        if unchanged {
            self.close_branch_dialog();
            return;
        }
        self.branches_ui().set_busy(true);
        let opened = self.branch_dialogs.opened.get();
        let message = match &upstream {
            Some(upstream) => format!("{branch} now tracks {upstream}."),
            None => format!("{branch} no longer tracks a remote branch."),
        };
        self.run_git_action_then(
            "Set upstream",
            move |action| {
                let upstream = upstream.map(|name| format!("{REMOTE_PREFIX}{name}"));
                action
                    .repository()
                    .set_upstream(&branch, upstream.as_deref())
            },
            move |controller, result| {
                controller.settle_branch_dialog(opened, result.is_ok());
                if result.is_ok() {
                    controller
                        .workspace
                        .toasts
                        .success("Upstream changed", &message);
                }
            },
        );
    }
}
