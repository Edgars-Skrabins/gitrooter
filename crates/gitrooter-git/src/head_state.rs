use std::fmt;

use crate::info::read_head;
use crate::{CommitId, Error, Head, Operation, Repository, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadState {
    pub branch: Option<String>,
    pub commit: Option<CommitId>,
}

impl fmt::Display for HeadState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.branch, &self.commit) {
            (Some(branch), _) => f.write_str(branch),
            (None, Some(commit)) => write!(f, "a detached HEAD at {}", commit.short()),
            (None, None) => f.write_str("a detached HEAD"),
        }
    }
}

impl Repository {
    pub fn head_state(&self) -> Result<HeadState> {
        let repo = self.gix();
        Ok(match read_head(&repo)? {
            Head::Unborn(branch) => HeadState {
                branch: Some(branch),
                commit: None,
            },
            Head::Detached(commit) => HeadState {
                branch: None,
                commit: Some(commit),
            },
            Head::Branch(branch) => HeadState {
                branch: Some(branch),
                commit: Some(CommitId::from_object_id(repo.head_id()?.detach())),
            },
        })
    }

    pub fn expect_head(&self, expected: &HeadState) -> Result<()> {
        let actual = self.head_state()?;
        if actual == *expected {
            return Ok(());
        }
        Err(Error::HeadChanged {
            expected: Box::new(expected.clone()),
            actual: Box::new(actual),
        })
    }

    pub fn expect_operation(&self, expected: Operation) -> Result<()> {
        let actual = self.info()?.operation;
        if actual == expected {
            return Ok(());
        }
        Err(Error::OperationChanged { expected, actual })
    }
}
