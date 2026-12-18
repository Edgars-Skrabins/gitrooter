use gitrooter_git::{Branch, Head, Remote};

use crate::BranchMenuKind;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BranchMenu {
    pub kind: BranchMenuKind,
    pub current: bool,
    pub elsewhere: bool,
    pub on_branch: bool,
    pub has_remotes: bool,
}

impl BranchMenu {
    pub fn new(branch: &Branch, head: Option<&Head>, remotes: &[Remote]) -> BranchMenu {
        BranchMenu {
            kind: if branch.is_local {
                BranchMenuKind::Local
            } else {
                BranchMenuKind::Remote
            },
            current: branch.is_head,
            elsewhere: !branch.is_head && branch.worktree_path.is_some(),
            on_branch: matches!(head, Some(Head::Branch(_))),
            has_remotes: !remotes.is_empty(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::windows::repository::sync_target::fixtures::{branch, remote, remote_branch};

    use super::*;

    #[test]
    fn describes_local_and_remote_branches() {
        let head = Head::Branch("main".to_owned());
        let menu = BranchMenu::new(&branch("main", None), Some(&head), &[]);
        assert_eq!(
            menu,
            BranchMenu {
                kind: BranchMenuKind::Local,
                current: true,
                elsewhere: false,
                on_branch: true,
                has_remotes: false,
            }
        );
        let menu = BranchMenu::new(&remote_branch("origin/x"), None, &[remote("origin")]);
        assert_eq!(menu.kind, BranchMenuKind::Remote);
        assert!(menu.has_remotes);
        assert!(!menu.on_branch);
    }

    #[test]
    fn branches_of_other_worktrees_are_elsewhere() {
        let mut agent = branch("agent", None);
        agent.is_head = false;
        agent.worktree_path = Some(PathBuf::from("/w/agent"));
        assert!(BranchMenu::new(&agent, None, &[]).elsewhere);
        agent.is_head = true;
        assert!(!BranchMenu::new(&agent, None, &[]).elsewhere);
    }
}
