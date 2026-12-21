use std::path::PathBuf;

use gitrooter_git::{
    Branch, CommitId, Error, LocalChanges, REMOTE_PREFIX, Remote, Repository, Result, Switched,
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

    fn run(&self, repository: &Repository, changes: LocalChanges) -> Result<Switched> {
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

    pub fn run(self, repository: &Repository, target: &CheckoutTarget) -> Result<Checkout> {
        let changes = match self {
            CheckoutPlan::Try | CheckoutPlan::Stash => LocalChanges::Keep,
            CheckoutPlan::Merge => LocalChanges::Merge,
            CheckoutPlan::Discard => LocalChanges::Discard,
        };
        if !self.stashes() {
            return target.run(repository, changes).map(|switched| Checkout {
                switched,
                stashed: false,
            });
        }
        let message = format!("Before checking out {}", target.name());
        let stash = match repository.stash_push(Some(&message), true, false, ALL_PATHS) {
            Ok(stash) => Some(stash),
            Err(Error::NothingToCommit) => None,
            Err(error) => return Err(error),
        };
        match (target.run(repository, changes), &stash) {
            (Ok(switched), _) => Ok(Checkout {
                switched,
                stashed: stash.is_some(),
            }),
            (Err(cause), Some(stash)) => Err(put_back(repository, stash, message, cause)),
            (Err(cause), None) => Err(cause),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checkout {
    pub switched: Switched,
    pub stashed: bool,
}

fn put_back(repository: &Repository, stash: &CommitId, message: String, cause: Error) -> Error {
    match repository.uncancellable().stash_restore(stash) {
        Ok(()) => cause,
        Err(error) => {
            tracing::warn!(%error, "could not put the stashed changes back");
            Error::ChangesInStash {
                stash: message,
                cause: Box::new(cause),
            }
        }
    }
}

pub fn conflict_message(target: &str, switched: &Switched) -> String {
    let mut message = format!(
        "{target} is checked out, but some of your changes conflict with it. Resolve them in Changes."
    );
    if let Some(stash) = &switched.autostash {
        message.push_str(&format!(
            " A copy of your changes is in the stash “{}”; drop it when you no longer need it.",
            stash.message
        ));
    }
    message
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextStep {
    Finish,
    Resolve,
    Ask,
    KeepDialog,
    CloseDialog,
}

pub fn next_step(plan: CheckoutPlan, result: &Result<Checkout>) -> NextStep {
    match (plan, result) {
        (_, Ok(checkout)) if !checkout.switched.conflicts.is_empty() => NextStep::Resolve,
        (_, Ok(_)) => NextStep::Finish,
        (CheckoutPlan::Try, Err(Error::UncommittedChanges)) => NextStep::Ask,
        (CheckoutPlan::Try, Err(_)) => NextStep::KeepDialog,
        (_, Err(_)) => NextStep::CloseDialog,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use gitrooter_git::{Stash, Timestamp};
    use tempfile::TempDir;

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
            assert_eq!(next_step(plan, &Ok(Checkout::default())), NextStep::Finish);
            assert_eq!(plan.discards(), choice == "discard");
            assert_eq!(plan.stashes(), choice == "stash");
        }
        assert_eq!(CheckoutPlan::for_choice("other"), None);
        assert_eq!(
            next_step(CheckoutPlan::Try, &Err(Error::NothingToCommit)),
            NextStep::KeepDialog
        );
    }

    #[test]
    fn conflicts_after_a_checkout_point_to_the_leftover_stash() {
        let mut switched = Switched {
            conflicts: vec!["a.txt".to_owned()],
            autostash: None,
        };
        let checkout = Checkout {
            switched: switched.clone(),
            stashed: false,
        };
        assert_eq!(
            next_step(CheckoutPlan::Merge, &Ok(checkout)),
            NextStep::Resolve
        );
        assert!(!conflict_message("feat", &switched).contains("stash"));
        switched.autostash = Some(Stash {
            index: 0,
            message: "autostash while switching to 'feat'".to_owned(),
            id: "a".repeat(40).parse().unwrap(),
            branch: None,
            time: Timestamp {
                seconds: 0,
                offset_seconds: 0,
            },
        });
        let message = conflict_message("feat", &switched);
        assert!(message.contains("autostash while switching to 'feat'"));
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    }

    fn dirty_repository() -> (TempDir, Repository) {
        let dir = TempDir::new().unwrap();
        let path = dir.path();
        git(path, &["init", "-q", "-b", "main"]);
        git(path, &["config", "user.name", "T"]);
        git(path, &["config", "user.email", "t@example.com"]);
        git(path, &["config", "core.autocrlf", "false"]);
        std::fs::write(path.join("a.txt"), "a\n").unwrap();
        git(path, &["add", "-A"]);
        git(path, &["commit", "-q", "-m", "first"]);
        std::fs::write(path.join("a.txt"), "local\n").unwrap();
        std::fs::write(path.join("new.txt"), "new\n").unwrap();
        let repository = Repository::open(path).unwrap();
        (dir, repository)
    }

    #[test]
    fn a_failed_checkout_puts_the_stashed_changes_back() {
        let (dir, repository) = dirty_repository();
        let before = git(dir.path(), &["status", "--porcelain"]);
        let gone = CheckoutTarget::Branch("gone".to_owned());
        let error = CheckoutPlan::Stash.run(&repository, &gone).unwrap_err();
        assert!(matches!(error, Error::GitFailed { .. }), "{error:?}");
        assert_eq!(git(dir.path(), &["status", "--porcelain"]), before);
        assert!(repository.stashes().unwrap().is_empty());
    }

    #[test]
    fn stashing_before_a_checkout_keeps_the_stash() {
        let (dir, repository) = dirty_repository();
        git(dir.path(), &["branch", "feat"]);
        let feat = CheckoutTarget::Branch("feat".to_owned());
        let checkout = CheckoutPlan::Stash.run(&repository, &feat).unwrap();
        assert!(checkout.stashed);
        assert_eq!(repository.stashes().unwrap().len(), 1);
        let main = CheckoutTarget::Branch("main".to_owned());
        let checkout = CheckoutPlan::Stash.run(&repository, &main).unwrap();
        assert!(!checkout.stashed);
    }
}
