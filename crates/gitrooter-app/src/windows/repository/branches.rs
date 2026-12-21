mod checkout;
mod delete;
mod menu;
mod names;
mod runs;
mod start_points;

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::{Branch, CommitId, Head, HeadState, short_ref_name};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::windows::repository::sidebar::{SidebarTarget, parse_target};
use crate::windows::repository::sync_target::{RemoteBranch, own_remote_branch, split_remote};
use crate::windows::repository::title::head_label;
use crate::windows::repository::{
    Confirmation, RepositoryController, ToastAction, count, failure_notice,
};
use crate::{BranchDialog, BranchesState, WorkspaceTab};

use checkout::CheckoutPlan;
use delete::DeleteCheck;
use names::name_feedback;
use start_points::start_points;

pub use checkout::CheckoutTarget;
pub use menu::{BranchAction, branch_menu, branches_header_menu};
pub use start_points::StartPoint;

const NO_UPSTREAM: &str = "No upstream";

#[derive(Debug, Clone)]
enum Pending {
    Create {
        starts: Vec<StartPoint>,
    },
    Checkout(CheckoutTarget),
    Merge {
        source: String,
        head: HeadState,
    },
    Rebase {
        onto: String,
        head: HeadState,
    },
    Delete {
        branch: String,
        upstream: Option<String>,
        remote: Option<RemoteBranch>,
        check: Option<DeleteCheck>,
    },
    Rename {
        branch: String,
        remote: Option<RemoteBranch>,
    },
    Upstream {
        branch: String,
        choices: Vec<String>,
    },
}

struct Deletion {
    branch: String,
    tip: CommitId,
    upstream: Option<String>,
    remote: Option<(RemoteBranch, CommitId)>,
}

#[derive(Default)]
pub struct BranchDialogs {
    pending: RefCell<Option<Pending>>,
    opened: Cell<u64>,
}

impl RepositoryController {
    pub(super) fn bind_branches(self: &Rc<Self>) {
        let ui = self.branches_ui();
        let weak = Rc::downgrade(self);
        ui.on_name_edited(move |name| {
            if let Some(controller) = weak.upgrade() {
                controller.check_branch_name(&name);
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_accepted(move || {
            if let Some(controller) = weak.upgrade() {
                controller.branch_dialog_accepted();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_checkout_chosen(move |choice| {
            if let Some(controller) = weak.upgrade() {
                controller.checkout_chosen(&choice);
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_cancelled(move || {
            if let Some(controller) = weak.upgrade()
                && !controller.branches_ui().get_busy()
            {
                controller.close_branch_dialog();
            }
        });
    }

    pub(super) fn branch_double_clicked(self: &Rc<Self>, full_ref: &str) {
        let Some(branch) = self.branch_by_ref(full_ref) else {
            return;
        };
        if branch.is_head {
            return;
        }
        if branch.is_local {
            self.checkout(CheckoutTarget::Branch(branch.name));
        } else {
            self.checkout_remote(&branch.name);
        }
    }

    pub fn checkout(self: &Rc<Self>, target: CheckoutTarget) {
        let elsewhere = target.worktree(self.snapshot().branches.as_deref().unwrap_or_default());
        if let Some(path) = elsewhere {
            self.toasts.info_with_action(
                "Checked out in another worktree",
                &format!(
                    "{} is checked out in {}. A branch can only be checked out in one worktree.",
                    target.name(),
                    path.display()
                ),
                ToastAction::ShowWorktree(path),
            );
            return;
        }
        self.run_checkout(target, CheckoutPlan::default());
    }

    pub fn checkout_remote(self: &Rc<Self>, remote_branch: &str) {
        self.checkout(self.remote_checkout_target(remote_branch));
    }

    pub fn show_worktree(self: &Rc<Self>, path: &Path) {
        self.select_tab(WorkspaceTab::Worktrees);
        self.worktrees.reveal(path);
    }

    pub fn open_create_branch(self: &Rc<Self>) {
        self.open_create_branch_at(None, "");
    }

    pub fn open_create_branch_at(self: &Rc<Self>, start: Option<StartPoint>, name: &str) {
        let given = start.is_some();
        let others = start
            .into_iter()
            .chain(self.selected_sidebar_branch())
            .chain(self.selected_commit())
            .collect();
        let head = self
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
        self.open_branch_dialog(BranchDialog::Create, Pending::Create { starts });
        self.show_branch_name(name);
    }

    pub fn open_merge(&self, source: &str) {
        let Some(head) = self.expected_head() else {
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
        let Some(head) = self.expected_head() else {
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
        let repository = Arc::clone(&self.repository);
        let weak = Rc::downgrade(self);
        self.spawn(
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

    pub fn delete_from_remote(self: &Rc<Self>, remote_branch: &str, tip: CommitId) {
        let target = split_remote(
            remote_branch,
            self.snapshot().remotes.as_deref().unwrap_or_default(),
        )
        .map(|(remote, branch)| RemoteBranch {
            remote: remote.to_owned(),
            branch: branch.to_owned(),
        });
        let Some(target) = target else {
            return;
        };
        let RemoteBranch { remote, branch } = &target;
        let confirmation = Confirmation {
            title: format!("Delete {branch} from {remote}?"),
            message: format!("The branch {branch} is deleted on the remote {remote} for everyone."),
            confirm_text: "Delete from remote".to_owned(),
            danger: true,
        };
        self.confirm(confirmation, move |controller| {
            controller.run_delete_remote(target, tip);
        });
    }

    pub(super) fn branch_command(self: &Rc<Self>, branch: &Branch, action: BranchAction) {
        let name = branch.name.as_str();
        match action {
            BranchAction::Checkout if branch.is_local => {
                self.checkout(CheckoutTarget::Branch(name.to_owned()));
            }
            BranchAction::Checkout => {
                let suggestion = match self.remote_checkout_target(name) {
                    CheckoutTarget::NewBranch { name, .. } => name,
                    _ => String::new(),
                };
                self.open_create_branch_at(Some(StartPoint::branch(branch)), &suggestion);
            }
            BranchAction::ShowWorktree => {
                if let Some(path) = &branch.worktree_path {
                    self.show_worktree(path);
                }
            }
            BranchAction::Merge => self.open_merge(&branch.full_ref),
            BranchAction::Rebase => self.open_rebase(&branch.full_ref),
            BranchAction::Create => {
                self.open_create_branch_at(Some(StartPoint::branch(branch)), "")
            }
            BranchAction::Rename => self.open_rename_branch(branch),
            BranchAction::Push => self.open_push(Some(name)),
            BranchAction::Upstream => self.open_set_upstream(branch),
            BranchAction::Delete => self.open_delete_branch(name),
            BranchAction::DeleteRemote => self.delete_from_remote(name, branch.target.clone()),
        }
    }

    fn open_rename_branch(&self, branch: &Branch) {
        let remote = self.own_remote_branch(branch);
        let ui = self.branches_ui();
        ui.set_subject(branch.name.as_str().into());
        ui.set_remote_branch(remote_label(remote.as_ref()).into());
        ui.set_include_remote(false);
        self.open_branch_dialog(
            BranchDialog::Rename,
            Pending::Rename {
                branch: branch.name.clone(),
                remote,
            },
        );
        self.show_branch_name(&branch.name);
    }

    fn open_set_upstream(&self, branch: &Branch) {
        let choices: Vec<String> = self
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

    fn branch_dialog_accepted(self: &Rc<Self>) {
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
        let name = ui.get_name().trim().to_owned();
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

    fn checkout_chosen(self: &Rc<Self>, choice: &str) {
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

    fn open_checkout_changes(&self, target: CheckoutTarget) {
        let files = self
            .snapshot()
            .status
            .as_ref()
            .map_or(0, |status| status.files.len());
        let ui = self.branches_ui();
        ui.set_subject(target.name().into());
        ui.set_changed_files(count(files));
        self.open_branch_dialog(BranchDialog::CheckoutChanges, Pending::Checkout(target));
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
                self.toasts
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

    fn check_branch_name(&self, name: &str) -> bool {
        let original = match self.branch_dialogs.pending.borrow().as_ref() {
            Some(Pending::Rename { branch, .. }) => Some(branch.clone()),
            _ => None,
        };
        let feedback = name_feedback(
            name.trim(),
            self.snapshot().branches.as_deref().unwrap_or_default(),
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

    fn close_branch_dialog(&self) {
        *self.branch_dialogs.pending.borrow_mut() = None;
        let ui = self.branches_ui();
        ui.set_busy(false);
        ui.set_dialog(BranchDialog::None);
    }

    fn settle_branch_dialog(&self, opened: u64, close: bool) -> bool {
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

    fn branches_ui(&self) -> BranchesState<'_> {
        self.window.global::<BranchesState>()
    }

    fn remote_checkout_target(&self, remote_branch: &str) -> CheckoutTarget {
        let snapshot = self.snapshot();
        CheckoutTarget::for_remote(
            remote_branch,
            snapshot.remotes.as_deref().unwrap_or_default(),
            snapshot.branches.as_deref().unwrap_or_default(),
        )
    }

    fn find_branch(&self, matches: impl Fn(&Branch) -> bool) -> Option<Branch> {
        self.snapshot()
            .branches
            .iter()
            .flatten()
            .find(|branch| matches(branch))
            .cloned()
    }

    pub(super) fn branch_by_ref(&self, full_ref: &str) -> Option<Branch> {
        self.find_branch(|branch| branch.full_ref == full_ref)
    }

    fn local_branch(&self, name: &str) -> Option<Branch> {
        self.find_branch(|branch| branch.is_local && branch.name == name)
    }

    fn own_remote_branch(&self, branch: &Branch) -> Option<RemoteBranch> {
        let snapshot = self.snapshot();
        own_remote_branch(
            branch,
            snapshot.branches.as_deref().unwrap_or_default(),
            snapshot.remotes.as_deref().unwrap_or_default(),
        )
    }

    fn current_head_name(&self) -> String {
        match self.snapshot().info.as_ref().map(|info| &info.head) {
            Some(Head::Branch(name)) => name.clone(),
            _ => "HEAD".to_owned(),
        }
    }

    fn selected_sidebar_branch(&self) -> Option<StartPoint> {
        let id = self.window.get_sidebar_selected_id();
        let branch = match parse_target(&id)? {
            SidebarTarget::Branch(full_ref) | SidebarTarget::RemoteBranch(full_ref) => {
                self.branch_by_ref(full_ref)?
            }
            _ => return None,
        };
        (!branch.is_head).then(|| StartPoint::branch(&branch))
    }

    fn selected_commit(&self) -> Option<StartPoint> {
        if self.window.get_selected_tab() != WorkspaceTab::History {
            return None;
        }
        self.history
            .selected_commit()
            .map(|id| StartPoint::commit(&id, ""))
    }
}

pub fn head_name(head: &HeadState) -> &str {
    head.branch.as_deref().unwrap_or("HEAD")
}

fn remote_label(remote: Option<&RemoteBranch>) -> String {
    remote.map_or_else(String::new, RemoteBranch::name)
}

pub fn string_model<'a>(items: impl Iterator<Item = &'a str>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from_iter(items.map(SharedString::from)))
}
