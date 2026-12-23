use gitrooter_git::{Branch, Head, Remote};

use crate::windows::repository::ref_menu::MenuItem;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchAction {
    Checkout,
    ShowWorktree,
    Merge,
    Rebase,
    Create,
    Rename,
    Push,
    Upstream,
    Delete,
    DeleteRemote,
    ShowPullRequest,
}

impl BranchAction {
    const ALL: [BranchAction; 11] = [
        BranchAction::Checkout,
        BranchAction::ShowWorktree,
        BranchAction::Merge,
        BranchAction::Rebase,
        BranchAction::Create,
        BranchAction::Rename,
        BranchAction::Push,
        BranchAction::Upstream,
        BranchAction::Delete,
        BranchAction::DeleteRemote,
        BranchAction::ShowPullRequest,
    ];

    pub fn id(self) -> &'static str {
        match self {
            BranchAction::Checkout => "branch.checkout",
            BranchAction::ShowWorktree => "branch.show-worktree",
            BranchAction::Merge => "branch.merge",
            BranchAction::Rebase => "branch.rebase",
            BranchAction::Create => "branch.create",
            BranchAction::Rename => "branch.rename",
            BranchAction::Push => "branch.push",
            BranchAction::Upstream => "branch.upstream",
            BranchAction::Delete => "branch.delete",
            BranchAction::DeleteRemote => "branch.delete-remote",
            BranchAction::ShowPullRequest => "branch.show-pull-request",
        }
    }

    pub fn parse(id: &str) -> Option<BranchAction> {
        BranchAction::ALL
            .into_iter()
            .find(|action| action.id() == id)
    }
}

pub fn branches_header_menu() -> Vec<MenuItem> {
    vec![MenuItem::action(BranchAction::Create.id(), "New branch…")]
}

pub fn branch_folder_menu() -> Vec<MenuItem> {
    vec![MenuItem::action(
        BranchAction::Create.id(),
        "New branch in this folder…",
    )]
}

pub fn branch_menu(branch: &Branch, head: Option<&Head>, remotes: &[Remote]) -> Vec<MenuItem> {
    if !branch.is_local {
        return vec![
            MenuItem::action(BranchAction::Checkout.id(), "Check out as new branch…"),
            MenuItem::action(BranchAction::Merge.id(), "Merge into current…"),
            MenuItem::Separator,
            MenuItem::danger(BranchAction::DeleteRemote.id(), "Delete from remote…"),
        ];
    }
    let current = branch.is_head;
    let elsewhere = !current && branch.worktree_path.is_some();
    let on_branch = matches!(head, Some(Head::Branch(_)));
    let has_remotes = !remotes.is_empty();
    let item = |action: BranchAction, text: &str, enabled: bool| {
        if enabled {
            MenuItem::action(action.id(), text)
        } else {
            MenuItem::disabled(action.id(), text)
        }
    };
    vec![
        if elsewhere {
            item(BranchAction::ShowWorktree, "Show worktree", true)
        } else {
            item(BranchAction::Checkout, "Check out", !current)
        },
        item(BranchAction::Merge, "Merge into current…", !current),
        item(
            BranchAction::Rebase,
            "Rebase current onto…",
            !current && on_branch,
        ),
        MenuItem::Separator,
        item(BranchAction::Create, "New branch from here…", true),
        item(BranchAction::Rename, "Rename…", true),
        MenuItem::Separator,
        item(BranchAction::Push, "Push…", has_remotes),
        item(BranchAction::Upstream, "Set upstream…", has_remotes),
        MenuItem::Separator,
        if current || elsewhere {
            item(BranchAction::Delete, "Delete…", false)
        } else {
            MenuItem::danger(BranchAction::Delete.id(), "Delete…")
        },
    ]
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::windows::repository::sync_target::fixtures::{branch, remote, remote_branch};

    use super::*;

    fn enabled(items: &[MenuItem]) -> Vec<&str> {
        items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action {
                    id,
                    disabled: false,
                    ..
                } => id.strip_prefix("branch."),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_current_branch_cannot_be_checked_out_merged_or_deleted() {
        let head = Head::Branch("main".to_owned());
        let menu = branch_menu(&branch("main", None), Some(&head), &[]);
        assert_eq!(enabled(&menu), ["create", "rename"]);
        let menu = branch_menu(&branch("main", None), Some(&head), &[remote("origin")]);
        assert_eq!(enabled(&menu), ["create", "rename", "push", "upstream"]);
    }

    #[test]
    fn other_branches_offer_everything_unless_head_is_detached() {
        let mut other = branch("feat", None);
        other.is_head = false;
        let head = Head::Branch("main".to_owned());
        let menu = branch_menu(&other, Some(&head), &[]);
        assert_eq!(
            enabled(&menu),
            ["checkout", "merge", "rebase", "create", "rename", "delete"]
        );
        assert!(!enabled(&branch_menu(&other, None, &[])).contains(&"rebase"));
    }

    #[test]
    fn branches_of_other_worktrees_show_their_worktree() {
        let mut agent = branch("agent", None);
        agent.is_head = false;
        agent.worktree_path = Some(PathBuf::from("/w/agent"));
        let menu = branch_menu(&agent, None, &[]);
        assert_eq!(
            enabled(&menu),
            ["show-worktree", "merge", "create", "rename"]
        );
    }

    #[test]
    fn remote_branches_have_their_own_menu() {
        let menu = branch_menu(&remote_branch("origin/x"), None, &[remote("origin")]);
        assert_eq!(enabled(&menu), ["checkout", "merge", "delete-remote"]);
    }
}
