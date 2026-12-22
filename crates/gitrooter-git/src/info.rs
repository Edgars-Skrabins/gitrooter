use std::path::PathBuf;

use gix::state::InProgress;

use crate::text::lossy;
use crate::{CommitId, Error, Repository, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryInfo {
    pub work_dir: Option<PathBuf>,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    pub is_bare: bool,
    pub is_linked_worktree: bool,
    pub head: Head,
    pub operation: Operation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryPaths {
    pub work_dir: Option<PathBuf>,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Head {
    Branch(String),
    Detached(CommitId),
    Unborn(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Operation {
    None,
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
    PatchSeries,
}

impl Repository {
    pub fn paths(&self) -> RepositoryPaths {
        let repo = self.gix();
        RepositoryPaths {
            work_dir: repo.workdir().map(PathBuf::from),
            git_dir: repo.git_dir().to_path_buf(),
            common_dir: repo.common_dir().to_path_buf(),
        }
    }

    pub fn info(&self) -> Result<RepositoryInfo> {
        let repo = self.gix();
        Ok(RepositoryInfo {
            work_dir: repo.workdir().map(PathBuf::from),
            git_dir: repo.git_dir().to_path_buf(),
            common_dir: repo.common_dir().to_path_buf(),
            is_bare: repo.is_bare(),
            is_linked_worktree: matches!(repo.kind(), gix::repository::Kind::LinkedWorkTree),
            head: read_head(&repo)?,
            operation: operation(repo.state()),
        })
    }
}

pub(crate) fn read_head(repo: &gix::Repository) -> Result<Head> {
    let head = repo.head()?;
    if let Some(name) = head.referent_name() {
        let name = lossy(name.shorten());
        return Ok(if head.is_unborn() {
            Head::Unborn(name)
        } else {
            Head::Branch(name)
        });
    }
    match head.id() {
        Some(id) => Ok(Head::Detached(CommitId::from_object_id(id.detach()))),
        None => Err(Error::UnexpectedOutput {
            message: "HEAD has neither a branch nor a commit".to_owned(),
        }),
    }
}

fn operation(state: Option<InProgress>) -> Operation {
    match state {
        None => Operation::None,
        Some(InProgress::ApplyMailbox) => Operation::PatchSeries,
        Some(InProgress::Merge) => Operation::Merge,
        Some(
            InProgress::Rebase | InProgress::RebaseInteractive | InProgress::ApplyMailboxRebase,
        ) => Operation::Rebase,
        Some(InProgress::CherryPick | InProgress::CherryPickSequence) => Operation::CherryPick,
        Some(InProgress::Revert | InProgress::RevertSequence) => Operation::Revert,
        Some(InProgress::Bisect) => Operation::Bisect,
    }
}
