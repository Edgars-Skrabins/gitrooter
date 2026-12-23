mod checkout;
mod delete;
mod dialogs;
mod lookups;
mod menu;
mod names;
mod runs;
mod start_points;
mod switcher;
mod view;

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use gitrooter_git::{Branch, CommitId, HeadState};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::windows::repository::branches::checkout::CheckoutPlan;
use crate::windows::repository::branches::delete::DeleteCheck;
use crate::windows::repository::sync_target::{RemoteBranch, split_remote};
use crate::windows::repository::{Confirmation, RefCommand, RepositoryController};
use crate::windows::toasts::ToastAction;
use crate::{BranchesState, WorkspaceTab};

pub use checkout::CheckoutTarget;
pub use menu::{BranchAction, branch_folder_menu, branch_menu, branches_header_menu};
pub use start_points::StartPoint;
pub use switcher::{first_choice, next_choice};
pub use view::BranchesView;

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
        ui.on_name_edited(move |_| {
            if let Some(controller) = weak.upgrade() {
                controller.check_branch_name(&controller.entered_branch_name());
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

    pub(super) fn handle_ref_command(self: &Rc<Self>, command: RefCommand) {
        match command {
            RefCommand::Checkout(target) => self.checkout(target),
            RefCommand::CheckoutRemote(branch) => self.checkout_remote(&branch),
            RefCommand::CreateBranch(start) => self.open_create_branch_at(Some(start), ""),
            RefCommand::CreateTag(commit) => self.open_create_tag(Some(commit)),
            RefCommand::Merge(source) => self.open_merge(&source),
            RefCommand::Rebase(onto) => self.open_rebase(&onto),
            RefCommand::Push(branch) => self.open_push(Some(&branch)),
            RefCommand::DeleteBranch(name) => self.open_delete_branch(&name),
            RefCommand::DeleteFromRemote { branch, tip } => {
                self.delete_from_remote(&branch, tip);
            }
            RefCommand::DeleteTag { name, target } => self.delete_tag(name, target),
            RefCommand::PushTag { name, remote } => self.push_tag(name, remote),
        }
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
        let elsewhere = target.worktree(
            self.workspace
                .snapshot()
                .branches
                .as_deref()
                .unwrap_or_default(),
        );
        if let Some(path) = elsewhere {
            self.workspace.toasts.info_with_action(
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

    pub fn delete_from_remote(self: &Rc<Self>, remote_branch: &str, tip: CommitId) {
        let target = split_remote(
            remote_branch,
            self.workspace
                .snapshot()
                .remotes
                .as_deref()
                .unwrap_or_default(),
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
            BranchAction::ShowPullRequest => {
                if let Some(pull_request) = self.pull_requests.of_branch(name) {
                    self.show_pull_request(pull_request.number);
                }
            }
        }
    }

    fn branches_ui(&self) -> BranchesState<'_> {
        self.workspace.window.global::<BranchesState>()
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
