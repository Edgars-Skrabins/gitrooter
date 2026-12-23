use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::{Branch, short_ref_name};

use crate::BranchDialog;
use crate::model_index::count;
use crate::windows::repository::branches::checkout::CheckoutPlan;
use crate::windows::repository::branches::delete::DeleteCheck;
use crate::windows::repository::branches::names::name_feedback;
use crate::windows::repository::branches::start_points::start_points;
use crate::windows::repository::branches::{
    CheckoutTarget, Deletion, NO_UPSTREAM, Pending, StartPoint, head_name, remote_label,
    string_model,
};
use crate::windows::repository::title::head_label;
use crate::windows::repository::{Confirmation, RepositoryController, failure_notice};

impl RepositoryController {
    pub fn open_create_branch(self: &Rc<Self>) {
        self.open_create_branch_at(None, "");
    }

    pub fn open_create_branch_at(self: &Rc<Self>, start: Option<StartPoint>, name: &str) {
        let given = start.is_some();
        let others = start
            .into_iter()
            .chain(self.selected_branch())
            .chain(self.selected_commit())
            .collect();
        let head = self
            .workspace
            .snapshot()
            .info
            .as_ref()
            .map_or_else(|| "HEAD".to_owned(), |info| head_label(&info.head));
        let (starts, index) = start_points(&head, others, given);
        let ui = self.branches_ui();
        ui.set_start_points(string_model(
            starts.iter().map(|start| start.label.as_str()),
        ));
        ui.set_start_index(count(index));
        ui.set_checkout(true);
        ui.set_foldered(false);
        self.open_branch_dialog(BranchDialog::Create, Pending::Create { starts });
        self.show_branch_name(name);
    }

    pub fn open_create_folder(self: &Rc<Self>, folder: &str) {
        self.open_create_branch_at(None, "");
        let ui = self.branches_ui();
        ui.set_folder(folder.into());
        ui.set_foldered(true);
        ui.set_checkout(false);
    }

    pub fn open_merge(&self, source: &str) {
        let Some(head) = self.workspace.expected_head() else {
            return;
        };
        let ui = self.branches_ui();
        ui.set_subject(short_ref_name(source).into());
        ui.set_target(head_name(&head).into());
        ui.set_fast_forward(true);
        self.open_branch_dialog(
            BranchDialog::Merge,
            Pending::Merge {
                source: source.to_owned(),
                head,
            },
        );
    }

    pub fn open_rebase(&self, onto: &str) {
        let Some(head) = self.workspace.expected_head() else {
            return;
        };
        let ui = self.branches_ui();
        ui.set_subject(short_ref_name(onto).into());
        ui.set_target(head_name(&head).into());
        self.open_branch_dialog(
            BranchDialog::Rebase,
            Pending::Rebase {
                onto: onto.to_owned(),
                head,
            },
        );
    }

    pub fn open_delete_branch(self: &Rc<Self>, name: &str) {
        let Some(branch) = self.local_branch(name) else {
            return;
        };
        let remote = self.own_remote_branch(&branch);
        let ui = self.branches_ui();
        ui.set_subject(name.into());
        ui.set_merged_into(self.current_head_name().into());
        ui.set_remote_branch(remote_label(remote.as_ref()).into());
        ui.set_include_remote(false);
        ui.set_force(false);
        ui.set_unmerged(false);
        ui.set_only_upstream(false);
        ui.set_checking(true);
        self.open_branch_dialog(
            BranchDialog::Delete,
            Pending::Delete {
                branch: name.to_owned(),
                upstream: branch.upstream.clone(),
                remote: remote.clone(),
                check: None,
            },
        );
        let opened = self.branch_dialogs.opened.get();
        let repository = Arc::clone(&self.workspace.repository);
        let weak = Rc::downgrade(self);
        self.workspace.spawn(
            move || {
                let upstream = branch.upstream.as_deref();
                DeleteCheck::load(&repository, &branch.name, upstream, remote.as_ref())
            },
            move |check| {
                if let Some(controller) = weak.upgrade() {
                    controller.delete_checked(opened, check);
                }
            },
        );
    }

    pub(super) fn open_rename_branch(&self, branch: &Branch) {
        let remote = self.own_remote_branch(branch);
        let ui = self.branches_ui();
        ui.set_subject(branch.name.as_str().into());
        ui.set_remote_branch(remote_label(remote.as_ref()).into());
        ui.set_include_remote(false);
        ui.set_foldered(false);
        self.open_branch_dialog(
            BranchDialog::Rename,
            Pending::Rename {
                branch: branch.name.clone(),
                remote,
            },
        );
        self.show_branch_name(&branch.name);
    }

    pub(super) fn open_set_upstream(&self, branch: &Branch) {
        let choices: Vec<String> = self
            .workspace
            .snapshot()
            .branches
            .iter()
            .flatten()
            .filter(|candidate| !candidate.is_local)
            .map(|candidate| candidate.name.clone())
            .collect();
        let selected = choices
            .iter()
            .position(|choice| Some(choice) == branch.upstream.as_ref())
            .map_or(0, |index| index + 1);
        let ui = self.branches_ui();
        ui.set_subject(branch.name.as_str().into());
        ui.set_upstreams(string_model(
            std::iter::once(NO_UPSTREAM).chain(choices.iter().map(String::as_str)),
        ));
        ui.set_upstream_index(count(selected));
        self.open_branch_dialog(
            BranchDialog::Upstream,
            Pending::Upstream {
                branch: branch.name.clone(),
                choices,
            },
        );
    }

    pub(super) fn open_checkout_changes(&self, target: CheckoutTarget) {
        let files = self
            .workspace
            .snapshot()
            .status
            .as_ref()
            .map_or(0, |status| status.files.len());
        let ui = self.branches_ui();
        ui.set_subject(target.name().into());
        ui.set_changed_files(count(files));
        self.open_branch_dialog(BranchDialog::CheckoutChanges, Pending::Checkout(target));
    }

    pub(super) fn branch_dialog_accepted(self: &Rc<Self>) {
        let ui = self.branches_ui();
        if ui.get_busy() {
            return;
        }
        let Some(pending) = self.branch_dialogs.pending.borrow().clone() else {
            return;
        };
        match pending {
            Pending::Create { starts } => self.accept_create(&starts),
            Pending::Merge { source, head } => {
                self.run_merge(source, head, !ui.get_fast_forward());
            }
            Pending::Rebase { onto, head } => self.run_rebase(onto, head),
            Pending::Delete {
                branch,
                upstream,
                remote,
                check: Some(check),
            } => {
                let remote = remote
                    .filter(|_| ui.get_include_remote())
                    .zip(check.remote_tip);
                let force = ui.get_force();
                if check.state.at_risk(remote.is_some()) && !force {
                    return;
                }
                self.run_delete(
                    Deletion {
                        branch,
                        tip: check.tip,
                        upstream,
                        remote,
                    },
                    force,
                );
            }
            Pending::Rename { branch, remote } => {
                let name = ui.get_name().trim().to_owned();
                if self.check_branch_name(&name) {
                    let remote = remote.filter(|_| ui.get_include_remote());
                    self.run_rename(branch, name, remote);
                }
            }
            Pending::Upstream { branch, choices } => {
                let upstream = usize::try_from(ui.get_upstream_index())
                    .ok()
                    .and_then(|index| index.checked_sub(1))
                    .and_then(|index| choices.get(index).cloned());
                self.run_set_upstream(branch, upstream);
            }
            Pending::Delete { .. } | Pending::Checkout(_) => {}
        }
    }

    fn accept_create(self: &Rc<Self>, starts: &[StartPoint]) {
        let ui = self.branches_ui();
        let name = self.entered_branch_name();
        if !self.check_branch_name(&name) {
            return;
        }
        let start = usize::try_from(ui.get_start_index())
            .ok()
            .and_then(|index| starts.get(index));
        let track = start.is_some_and(|start| start.remote);
        let start = start.and_then(|start| start.revision.clone());
        if ui.get_checkout() {
            let target = CheckoutTarget::NewBranch { name, start, track };
            self.run_checkout(target, CheckoutPlan::default());
        } else {
            self.run_create(name, start);
        }
    }

    pub(super) fn checkout_chosen(self: &Rc<Self>, choice: &str) {
        if self.branches_ui().get_busy() {
            return;
        }
        let Some(Pending::Checkout(target)) = self.branch_dialogs.pending.borrow().clone() else {
            return;
        };
        let Some(plan) = CheckoutPlan::for_choice(choice) else {
            return;
        };
        if !plan.discards() {
            self.run_checkout(target, plan);
            return;
        }
        let confirmation = Confirmation {
            title: "Discard local changes?".to_owned(),
            message: format!(
                "Every uncommitted change to tracked files is thrown away, and untracked files in the way are replaced, when {} is checked out. This cannot be undone.",
                target.name()
            ),
            confirm_text: "Discard and check out".to_owned(),
            danger: true,
        };
        self.confirm(confirmation, move |controller| {
            controller.run_checkout(target, plan);
        });
    }

    fn delete_checked(&self, opened: u64, loaded: gitrooter_git::Result<DeleteCheck>) {
        if self.branch_dialogs.opened.get() != opened {
            return;
        }
        let loaded = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                self.close_branch_dialog();
                let notice = failure_notice("Delete branch", &error);
                self.workspace
                    .toasts
                    .error(&notice.title, &notice.message, &notice.details);
                return;
            }
        };
        let state = loaded.state;
        if let Some(Pending::Delete { check, .. }) =
            self.branch_dialogs.pending.borrow_mut().as_mut()
        {
            *check = Some(loaded);
        }
        let ui = self.branches_ui();
        ui.set_unmerged(state.at_risk(false));
        ui.set_only_upstream(!state.at_risk(false) && state.at_risk(true));
        ui.set_checking(false);
    }

    pub(super) fn entered_branch_name(&self) -> String {
        let ui = self.branches_ui();
        let name = ui.get_name().trim().to_owned();
        if !ui.get_foldered() {
            return name;
        }
        match ui.get_folder().trim().trim_matches('/') {
            "" => String::new(),
            _ if name.is_empty() => name,
            folder => format!("{folder}/{name}"),
        }
    }

    pub(super) fn check_branch_name(&self, name: &str) -> bool {
        let original = match self.branch_dialogs.pending.borrow().as_ref() {
            Some(Pending::Rename { branch, .. }) => Some(branch.clone()),
            _ => None,
        };
        let feedback = name_feedback(
            name.trim(),
            self.workspace
                .snapshot()
                .branches
                .as_deref()
                .unwrap_or_default(),
            original.as_deref(),
        );
        let ui = self.branches_ui();
        ui.set_name_error(feedback.error.into());
        ui.set_name_valid(feedback.valid);
        feedback.valid
    }

    fn show_branch_name(&self, name: &str) {
        self.branches_ui().set_name(name.into());
        self.check_branch_name(name);
    }

    fn open_branch_dialog(&self, dialog: BranchDialog, pending: Pending) {
        *self.branch_dialogs.pending.borrow_mut() = Some(pending);
        self.branch_dialogs
            .opened
            .set(self.branch_dialogs.opened.get() + 1);
        let ui = self.branches_ui();
        ui.set_busy(false);
        ui.set_dialog(dialog);
    }

    pub(super) fn close_branch_dialog(&self) {
        *self.branch_dialogs.pending.borrow_mut() = None;
        let ui = self.branches_ui();
        ui.set_busy(false);
        ui.set_dialog(BranchDialog::None);
    }

    pub(super) fn settle_branch_dialog(&self, opened: u64, close: bool) -> bool {
        if self.branch_dialogs.opened.get() != opened {
            return false;
        }
        if close {
            self.close_branch_dialog();
        } else {
            self.branches_ui().set_busy(false);
        }
        true
    }
}
