use gitrooter_git::{Branch, Head};

use crate::WorkspaceTab;
use crate::windows::repository::RepositoryController;
use crate::windows::repository::branches::checkout::CheckoutTarget;
use crate::windows::repository::branches::start_points::StartPoint;
use crate::windows::repository::ref_tree::{RefTarget, parse_target};
use crate::windows::repository::sync_target::{RemoteBranch, own_remote_branch};

impl RepositoryController {
    pub(super) fn remote_checkout_target(&self, remote_branch: &str) -> CheckoutTarget {
        let snapshot = self.workspace.snapshot();
        CheckoutTarget::for_remote(
            remote_branch,
            snapshot.remotes.as_deref().unwrap_or_default(),
            snapshot.branches.as_deref().unwrap_or_default(),
        )
    }

    fn find_branch(&self, matches: impl Fn(&Branch) -> bool) -> Option<Branch> {
        self.workspace
            .snapshot()
            .branches
            .iter()
            .flatten()
            .find(|branch| matches(branch))
            .cloned()
    }

    pub(super) fn branch_by_ref(&self, full_ref: &str) -> Option<Branch> {
        self.find_branch(|branch| branch.full_ref == full_ref)
    }

    pub(super) fn local_branch(&self, name: &str) -> Option<Branch> {
        self.find_branch(|branch| branch.is_local && branch.name == name)
    }

    pub(super) fn own_remote_branch(&self, branch: &Branch) -> Option<RemoteBranch> {
        let snapshot = self.workspace.snapshot();
        own_remote_branch(
            branch,
            snapshot.branches.as_deref().unwrap_or_default(),
            snapshot.remotes.as_deref().unwrap_or_default(),
        )
    }

    pub(super) fn current_head_name(&self) -> String {
        match self
            .workspace
            .snapshot()
            .info
            .as_ref()
            .map(|info| &info.head)
        {
            Some(Head::Branch(name)) => name.clone(),
            _ => "HEAD".to_owned(),
        }
    }

    pub(super) fn selected_branch(&self) -> Option<StartPoint> {
        if self.workspace.window.get_selected_tab() != WorkspaceTab::Branches {
            return None;
        }
        let id = self.branches.selected_id();
        let branch = match parse_target(&id)? {
            RefTarget::Branch(full_ref) | RefTarget::RemoteBranch(full_ref) => {
                self.branch_by_ref(full_ref)?
            }
            _ => return None,
        };
        (!branch.is_head).then(|| StartPoint::branch(&branch))
    }

    pub(super) fn selected_commit(&self) -> Option<StartPoint> {
        if self.workspace.window.get_selected_tab() != WorkspaceTab::History {
            return None;
        }
        self.history
            .selected_commit()
            .map(|id| StartPoint::commit(&id, ""))
    }
}
