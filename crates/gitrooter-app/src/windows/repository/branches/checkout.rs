use std::path::PathBuf;

use gitrooter_git::{
    Branch, CommitId, Error, LocalChanges, REMOTE_PREFIX, Remote, Repository, Result,
};

use crate::windows::repository::sync_target::split_remote;

const ALL_PATHS: &[&str] = &[];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckoutTarget {
    Branch(String),
    NewBranch {
        name: String,
        start: Option<String>,
        track: bool,
    },
    Commit {
        id: CommitId,
        label: String,
    },
}

impl CheckoutTarget {
    pub fn for_remote(
        remote_branch: &str,
        remotes: &[Remote],
        branches: &[Branch],
    ) -> CheckoutTarget {
        let local = split_remote(remote_branch, remotes)
            .map_or(remote_branch, |(_, branch)| branch)
            .to_owned();
        if branches
            .iter()
            .any(|branch| branch.is_local && branch.name == local)
        {
            return CheckoutTarget::Branch(local);
        }
        CheckoutTarget::NewBranch {
            name: local,
            start: Some(format!("{REMOTE_PREFIX}{remote_branch}")),
            track: true,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            CheckoutTarget::Branch(name) | CheckoutTarget::NewBranch { name, .. } => name,
            CheckoutTarget::Commit { label, .. } => label,
        }
    }

    pub fn worktree(&self, branches: &[Branch]) -> Option<PathBuf> {
        let CheckoutTarget::Branch(name) = self else {
            return None;
        };
        branches
            .iter()
            .find(|branch| branch.is_local && branch.name == *name)
            .filter(|branch| !branch.is_head)
            .and_then(|branch| branch.worktree_path.clone())
    }

    pub fn success(&self) -> (&'static str, String) {
        match self {
            CheckoutTarget::Branch(name) => {
                ("Switched branch", format!("{name} is now checked out."))
            }
            CheckoutTarget::NewBranch { name, .. } => {
                ("Branch created", format!("{name} is now checked out."))
            }
            CheckoutTarget::Commit { label, .. } => {
                ("Checked out", format!("HEAD is now detached at {label}."))
            }
        }
    }

    fn run(&self, repository: &Repository, changes: LocalChanges) -> Result<()> {
        match self {
            CheckoutTarget::Branch(name) => repository.switch_branch(name, changes),
            CheckoutTarget::NewBranch { name, start, track } => {
                repository.switch_new_branch(name, start.as_deref(), *track, changes)
            }
            CheckoutTarget::Commit { id, .. } => repository.switch_detached(id, changes),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CheckoutPlan {
    #[default]
    Try,
    Stash,
    Merge,
    Discard,
}

impl CheckoutPlan {
    pub fn for_choice(choice: &str) -> Option<CheckoutPlan> {
        match choice {
            "stash" => Some(CheckoutPlan::Stash),
            "merge" => Some(CheckoutPlan::Merge),
            "discard" => Some(CheckoutPlan::Discard),
            _ => None,
        }
    }

    pub fn discards(self) -> bool {
        self == CheckoutPlan::Discard
    }

    pub fn stashes(self) -> bool {
        self == CheckoutPlan::Stash
    }

    pub fn reports(self, error: &Error) -> bool {
        self != CheckoutPlan::Try || !matches!(error, Error::UncommittedChanges)
    }

    pub fn run(self, repository: &Repository, target: &CheckoutTarget) -> Result<()> {
        let changes = match self {
            CheckoutPlan::Try | CheckoutPlan::Stash => LocalChanges::Keep,
            CheckoutPlan::Merge => LocalChanges::Merge,
            CheckoutPlan::Discard => LocalChanges::Discard,
        };
        if self.stashes() {
            let message = format!("Before checking out {}", target.name());
            repository.stash_push(Some(&message), true, false, ALL_PATHS)?;
        }
        target.run(repository, changes)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextStep {
    Finish,
    Ask,
    KeepDialog,
    CloseDialog,
}

pub fn next_step(plan: CheckoutPlan, result: &Result<()>) -> NextStep {
    match (plan, result) {
        (_, Ok(())) => NextStep::Finish,
        (CheckoutPlan::Try, Err(Error::UncommittedChanges)) => NextStep::Ask,
        (CheckoutPlan::Try, Err(_)) => NextStep::KeepDialog,
        (_, Err(_)) => NextStep::CloseDialog,
    }
}

#[cfg(test)]
mod tests {
    use crate::windows::repository::sync_target::fixtures::{branch, remote, remote_branch};

    use super::*;

    #[test]
    fn remote_branches_switch_to_their_local_branch_or_create_one() {
        let remotes = [remote("origin")];
        let branches = [branch("main", None), remote_branch("origin/feat/x")];
        assert_eq!(
            CheckoutTarget::for_remote("origin/main", &remotes, &branches),
            CheckoutTarget::Branch("main".to_owned())
        );
        assert_eq!(
            CheckoutTarget::for_remote("origin/feat/x", &remotes, &branches),
            CheckoutTarget::NewBranch {
                name: "feat/x".to_owned(),
                start: Some("refs/remotes/origin/feat/x".to_owned()),
                track: true,
            }
        );
    }

    #[test]
    fn branches_in_other_worktrees_are_recognised() {
        let path = PathBuf::from("/w/agent");
        let mut agent = branch("agent", None);
        agent.is_head = false;
        agent.worktree_path = Some(path.clone());
        let mut main = branch("main", None);
        main.worktree_path = Some(PathBuf::from("/w/main"));
        let branches = [agent, main];
        let target = |name: &str| CheckoutTarget::Branch(name.to_owned());
        assert_eq!(target("agent").worktree(&branches), Some(path));
        assert_eq!(target("main").worktree(&branches), None);
        assert_eq!(target("gone").worktree(&branches), None);
    }

    #[test]
    fn only_a_plain_checkout_asks_about_uncommitted_changes() {
        let blocked = Err(Error::UncommittedChanges);
        assert_eq!(next_step(CheckoutPlan::Try, &blocked), NextStep::Ask);
        assert!(!CheckoutPlan::Try.reports(&Error::UncommittedChanges));
        assert!(CheckoutPlan::Try.reports(&Error::NothingToCommit));
        for choice in ["stash", "merge", "discard"] {
            let plan = CheckoutPlan::for_choice(choice).unwrap();
            assert_eq!(next_step(plan, &blocked), NextStep::CloseDialog);
            assert!(plan.reports(&Error::UncommittedChanges));
            assert_eq!(next_step(plan, &Ok(())), NextStep::Finish);
            assert_eq!(plan.discards(), choice == "discard");
            assert_eq!(plan.stashes(), choice == "stash");
        }
        assert_eq!(CheckoutPlan::for_choice("other"), None);
        assert_eq!(
            next_step(CheckoutPlan::Try, &Err(Error::NothingToCommit)),
            NextStep::KeepDialog
        );
    }
}
