use gitrooter_git::{
    Branch, Error, Head, HeadState, Remote, Repository, RepositoryInfo, Stash, Tag, WorkingStatus,
    Worktree,
};

use crate::windows::repository::reload::ReloadKind;

#[derive(Debug, Clone, Default)]
pub struct RepositorySnapshot {
    pub info: Option<RepositoryInfo>,
    pub branches: Option<Vec<Branch>>,
    pub remotes: Option<Vec<Remote>>,
    pub tags: Option<Vec<Tag>>,
    pub stashes: Option<Vec<Stash>>,
    pub status: Option<WorkingStatus>,
    pub worktrees: Option<Vec<Worktree>>,
}

#[derive(Debug)]
pub enum Loaded {
    Info(RepositoryInfo),
    Branches(Vec<Branch>),
    Remotes(Vec<Remote>),
    Tags(Vec<Tag>),
    Stashes(Vec<Stash>),
    Status(WorkingStatus),
    Worktrees(Vec<Worktree>),
}

pub fn load(repository: &Repository, kind: ReloadKind) -> gitrooter_git::Result<Loaded> {
    Ok(match kind {
        ReloadKind::Info => Loaded::Info(repository.info()?),
        ReloadKind::Branches => Loaded::Branches(repository.branches()?),
        ReloadKind::Remotes => Loaded::Remotes(repository.remotes()?),
        ReloadKind::Tags => Loaded::Tags(repository.tags()?),
        ReloadKind::Stashes => Loaded::Stashes(repository.stashes()?),
        ReloadKind::Status => match repository.status() {
            Err(Error::NoWorkingTree) => Loaded::Status(WorkingStatus::default()),
            status => Loaded::Status(status?),
        },
        ReloadKind::Worktrees => Loaded::Worktrees(repository.worktrees()?),
    })
}

impl RepositorySnapshot {
    pub fn apply(&mut self, loaded: Loaded) {
        match loaded {
            Loaded::Info(info) => self.info = Some(info),
            Loaded::Branches(branches) => self.branches = Some(branches),
            Loaded::Remotes(remotes) => self.remotes = Some(remotes),
            Loaded::Tags(tags) => self.tags = Some(tags),
            Loaded::Stashes(stashes) => self.stashes = Some(stashes),
            Loaded::Status(status) => self.status = Some(status),
            Loaded::Worktrees(worktrees) => self.worktrees = Some(worktrees),
        }
    }

    pub fn current_branch(&self) -> Option<&Branch> {
        self.branches
            .as_deref()?
            .iter()
            .find(|branch| branch.is_local && branch.is_head)
    }

    pub fn head_state(&self) -> Option<HeadState> {
        let (branch, commit) = match &self.info.as_ref()?.head {
            Head::Unborn(name) => (Some(name), None),
            Head::Detached(commit) => (None, Some(commit.clone())),
            Head::Branch(name) => {
                let branch = self
                    .branches
                    .as_deref()?
                    .iter()
                    .find(|branch| branch.is_local && branch.name == *name)?;
                (Some(name), Some(branch.target.clone()))
            }
        };
        Some(HeadState {
            branch: branch.cloned(),
            commit,
        })
    }

    pub fn ahead_behind(&self) -> (usize, usize) {
        match (self.current_branch(), &self.status) {
            (Some(branch), _) => (branch.ahead, branch.behind),
            (None, Some(status)) => (status.ahead, status.behind),
            (None, None) => (0, 0),
        }
    }

    pub fn upstream(&self) -> Option<&str> {
        self.current_branch()
            .and_then(|branch| branch.upstream.as_deref())
            .or_else(|| self.status.as_ref()?.upstream.as_deref())
    }

    pub fn conflict_count(&self) -> usize {
        self.status.as_ref().map_or(0, |status| {
            status
                .files
                .iter()
                .filter(|file| file.is_conflicted)
                .count()
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gitrooter_git::{CommitId, Operation};

    use super::*;

    fn branch(name: &str, is_head: bool, ahead: usize, behind: usize) -> Branch {
        Branch {
            name: name.to_owned(),
            full_ref: format!("refs/heads/{name}"),
            is_local: true,
            is_head,
            target: "0123456789abcdef0123456789abcdef01234567"
                .parse::<CommitId>()
                .unwrap(),
            upstream: Some(format!("origin/{name}")),
            ahead,
            behind,
            worktree_path: None,
            committed_at: 0,
        }
    }

    #[test]
    fn the_head_state_names_the_branch_and_its_commit() {
        let info = |head| RepositoryInfo {
            work_dir: None,
            git_dir: PathBuf::from("repo/.git"),
            common_dir: PathBuf::from("repo/.git"),
            is_bare: false,
            is_linked_worktree: false,
            head,
            operation: Operation::None,
        };
        let main = branch("main", true, 0, 0);
        let commit = main.target.clone();
        let mut snapshot = RepositorySnapshot::default();
        assert_eq!(snapshot.head_state(), None);
        snapshot.apply(Loaded::Info(info(Head::Branch("main".to_owned()))));
        assert_eq!(snapshot.head_state(), None);
        snapshot.apply(Loaded::Branches(vec![main]));
        let state = snapshot.head_state().unwrap();
        assert_eq!(state.branch.as_deref(), Some("main"));
        assert_eq!(state.commit, Some(commit.clone()));
        snapshot.apply(Loaded::Info(info(Head::Detached(commit.clone()))));
        let state = snapshot.head_state().unwrap();
        assert_eq!((state.branch, state.commit), (None, Some(commit)));
        snapshot.apply(Loaded::Info(info(Head::Unborn("new".to_owned()))));
        let state = snapshot.head_state().unwrap();
        assert_eq!((state.branch.as_deref(), state.commit), (Some("new"), None));
    }

    #[test]
    fn counts_come_from_the_current_branch_then_the_status() {
        let mut snapshot = RepositorySnapshot::default();
        assert_eq!(snapshot.ahead_behind(), (0, 0));
        assert_eq!(snapshot.upstream(), None);
        snapshot.apply(Loaded::Status(WorkingStatus {
            upstream: Some("origin/x".to_owned()),
            ahead: 5,
            behind: 6,
            ..WorkingStatus::default()
        }));
        assert_eq!(snapshot.ahead_behind(), (5, 6));
        assert_eq!(snapshot.upstream(), Some("origin/x"));
        snapshot.apply(Loaded::Branches(vec![
            branch("other", false, 9, 9),
            branch("main", true, 1, 2),
        ]));
        assert_eq!(snapshot.ahead_behind(), (1, 2));
        assert_eq!(snapshot.upstream(), Some("origin/main"));
    }
}
