use gitrooter_git::{Branch, REMOTE_PREFIX, Repository, Result};

const HEAD: &str = "HEAD";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MergeState {
    pub in_head: bool,
    pub in_upstream: Option<bool>,
}

impl MergeState {
    pub fn load(repository: &Repository, branch: &Branch) -> Result<MergeState> {
        let in_upstream = branch.upstream.as_ref().and_then(|upstream| {
            let upstream = format!("{REMOTE_PREFIX}{upstream}");
            repository.is_merged(&branch.full_ref, &upstream).ok()
        });
        Ok(MergeState {
            in_head: repository.is_merged(&branch.full_ref, HEAD)?,
            in_upstream,
        })
    }

    pub fn at_risk(self, deletes_remote: bool) -> bool {
        let kept_by_upstream = self.in_upstream == Some(true) && !deletes_remote;
        !self.in_head && !kept_by_upstream
    }

    pub fn needs_force(self) -> bool {
        !self.in_upstream.unwrap_or(self.in_head)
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

    #[test]
    fn force_is_passed_when_git_would_refuse() {
        assert!(!state(true, None).needs_force());
        assert!(state(true, Some(false)).needs_force());
        assert!(!state(false, Some(true)).needs_force());
        assert!(state(false, None).needs_force());
    }
}
