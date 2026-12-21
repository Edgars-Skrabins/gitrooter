use gitrooter_git::{BRANCH_PREFIX, CommitId, Error, REMOTE_PREFIX, Repository, Result};

use crate::windows::repository::sync_target::RemoteBranch;

const HEAD: &str = "HEAD";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteCheck {
    pub tip: CommitId,
    pub remote_tip: Option<CommitId>,
    pub state: MergeState,
}

impl DeleteCheck {
    pub fn load(
        repository: &Repository,
        branch: &str,
        upstream: Option<&str>,
        remote: Option<&RemoteBranch>,
    ) -> Result<DeleteCheck> {
        let full_ref = format!("{BRANCH_PREFIX}{branch}");
        let tip = repository
            .ref_target(&full_ref)?
            .ok_or_else(|| Error::InvalidRevision {
                revision: branch.to_owned(),
            })?;
        let remote_tip = match remote {
            Some(remote) => repository.ref_target(&format!("{REMOTE_PREFIX}{}", remote.name()))?,
            None => None,
        };
        let state = MergeState::load(repository, &tip, upstream)?;
        Ok(DeleteCheck {
            tip,
            remote_tip,
            state,
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MergeState {
    pub in_head: bool,
    pub in_upstream: Option<bool>,
}

impl MergeState {
    pub fn load(
        repository: &Repository,
        tip: &CommitId,
        upstream: Option<&str>,
    ) -> Result<MergeState> {
        let in_upstream = upstream.and_then(|upstream| {
            let upstream = format!("{REMOTE_PREFIX}{upstream}");
            repository.is_merged(tip.as_str(), &upstream).ok()
        });
        Ok(MergeState {
            in_head: repository.is_merged(tip.as_str(), HEAD)?,
            in_upstream,
        })
    }

    pub fn at_risk(self, deletes_remote: bool) -> bool {
        let kept_by_upstream = self.in_upstream == Some(true) && !deletes_remote;
        !self.in_head && !kept_by_upstream
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(in_head: bool, in_upstream: Option<bool>) -> MergeState {
        MergeState {
            in_head,
            in_upstream,
        }
    }

    #[test]
    fn commits_kept_by_head_or_the_upstream_are_safe() {
        assert!(!state(true, None).at_risk(true));
        assert!(state(false, None).at_risk(false));
        assert!(!state(false, Some(true)).at_risk(false));
        assert!(state(false, Some(true)).at_risk(true));
        assert!(state(false, Some(false)).at_risk(false));
        assert!(MergeState::default().at_risk(false));
    }
}
