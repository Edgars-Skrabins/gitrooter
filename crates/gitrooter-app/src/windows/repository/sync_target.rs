use gitrooter_git::{Branch, Head, Remote};

const DEFAULT_REMOTE: &str = "origin";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushTarget {
    pub remote: String,
    pub branch: String,
    pub set_upstream: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PushTargetError {
    #[error("HEAD is not on a branch")]
    NoBranch,
    #[error("the repository has no remote")]
    NoRemote,
}

pub fn push_target(
    head: Option<&Head>,
    branches: &[Branch],
    remotes: &[Remote],
) -> Result<PushTarget, PushTargetError> {
    let Some(Head::Branch(name)) = head else {
        return Err(PushTargetError::NoBranch);
    };
    let upstream = branches
        .iter()
        .find(|branch| branch.is_local && branch.name == *name)
        .and_then(|branch| branch.upstream.as_deref());
    if let Some((remote, _)) = upstream.and_then(|upstream| split_remote(upstream, remotes)) {
        return Ok(PushTarget {
            remote: remote.to_owned(),
            branch: name.clone(),
            set_upstream: false,
        });
    }
    let remote = remotes
        .iter()
        .find(|remote| remote.name == DEFAULT_REMOTE)
        .or_else(|| remotes.first())
        .ok_or(PushTargetError::NoRemote)?;
    Ok(PushTarget {
        remote: remote.name.clone(),
        branch: name.clone(),
        set_upstream: true,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranch {
    pub remote: String,
    pub branch: String,
}

impl RemoteBranch {
    pub fn name(&self) -> String {
        format!("{}/{}", self.remote, self.branch)
    }
}

pub fn own_remote_branch(
    branch: &Branch,
    branches: &[Branch],
    remotes: &[Remote],
) -> Option<RemoteBranch> {
    let upstream = branch.upstream.as_deref()?;
    let (remote, name) = split_remote(upstream, remotes)?;
    let exists = branches
        .iter()
        .any(|candidate| !candidate.is_local && candidate.name == upstream);
    (exists && name == branch.name).then(|| RemoteBranch {
        remote: remote.to_owned(),
        branch: name.to_owned(),
    })
}

pub fn default_remote(remotes: &[Remote], upstream: Option<&str>) -> Option<usize> {
    let wanted = upstream
        .and_then(|upstream| split_remote(upstream, remotes))
        .map_or(DEFAULT_REMOTE, |(remote, _)| remote);
    remotes
        .iter()
        .position(|remote| remote.name == wanted)
        .or_else(|| (!remotes.is_empty()).then_some(0))
}

pub fn split_remote<'a>(name: &'a str, remotes: &[Remote]) -> Option<(&'a str, &'a str)> {
    remotes
        .iter()
        .filter_map(|remote| {
            let rest = name.strip_prefix(remote.name.as_str())?.strip_prefix('/')?;
            Some((&name[..remote.name.len()], rest))
        })
        .max_by_key(|(remote, _)| remote.len())
}

#[cfg(test)]
pub mod fixtures {
    use gitrooter_git::{Branch, CommitId, Remote};

    pub fn branch(name: &str, upstream: Option<&str>) -> Branch {
        Branch {
            name: name.to_owned(),
            full_ref: format!("refs/heads/{name}"),
            is_local: true,
            is_head: true,
            target: "0123456789abcdef0123456789abcdef01234567"
                .parse::<CommitId>()
                .unwrap(),
            upstream: upstream.map(str::to_owned),
            ahead: 0,
            behind: 0,
            worktree_path: None,
            committed_at: 0,
        }
    }

    pub fn remote_branch(name: &str) -> Branch {
        Branch {
            full_ref: format!("refs/remotes/{name}"),
            is_local: false,
            is_head: false,
            ..branch(name, None)
        }
    }

    pub fn remote(name: &str) -> Remote {
        Remote {
            name: name.to_owned(),
            fetch_url: None,
            push_url: None,
            has_own_push_url: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use gitrooter_git::CommitId;

    use super::fixtures::{branch, remote, remote_branch};
    use super::*;

    fn head(name: &str) -> Head {
        Head::Branch(name.to_owned())
    }

    #[test]
    fn pushes_to_the_upstream_remote() {
        let remotes = [remote("origin"), remote("fork"), remote("fork/team")];
        let branches = [branch("feat/x", Some("fork/team/feat/x"))];
        assert_eq!(
            push_target(Some(&head("feat/x")), &branches, &remotes),
            Ok(PushTarget {
                remote: "fork/team".to_owned(),
                branch: "feat/x".to_owned(),
                set_upstream: false,
            })
        );
    }

    #[test]
    fn branches_without_upstream_go_to_origin_and_set_it() {
        let remotes = [remote("backup"), remote("origin")];
        let branches = [branch("main", None)];
        assert_eq!(
            push_target(Some(&head("main")), &branches, &remotes),
            Ok(PushTarget {
                remote: "origin".to_owned(),
                branch: "main".to_owned(),
                set_upstream: true,
            })
        );
        let remotes = [remote("backup")];
        assert_eq!(
            push_target(Some(&head("main")), &branches, &remotes)
                .unwrap()
                .remote,
            "backup"
        );
    }

    #[test]
    fn remote_branch_names_split_on_the_longest_remote() {
        let remotes = [remote("origin"), remote("team"), remote("team/backup")];
        assert_eq!(
            split_remote("origin/feature/x", &remotes),
            Some(("origin", "feature/x"))
        );
        assert_eq!(
            split_remote("team/backup/main", &remotes),
            Some(("team/backup", "main"))
        );
        assert_eq!(split_remote("team/main", &remotes), Some(("team", "main")));
        assert_eq!(split_remote("other/main", &remotes), None);
        assert_eq!(split_remote("originx/main", &remotes), None);
    }

    #[test]
    fn the_upstream_remote_is_preselected_then_origin() {
        let remotes = [remote("fork"), remote("origin"), remote("fork/team")];
        assert_eq!(default_remote(&remotes, Some("fork/team/main")), Some(2));
        assert_eq!(default_remote(&remotes, Some("fork/main")), Some(0));
        assert_eq!(default_remote(&remotes, None), Some(1));
        assert_eq!(default_remote(&[remote("backup")], None), Some(0));
        assert_eq!(default_remote(&[], None), None);
    }

    #[test]
    fn only_an_existing_upstream_of_the_same_name_belongs_to_a_branch() {
        let remotes = [remote("origin")];
        let branches = [remote_branch("origin/feat"), remote_branch("origin/main")];
        let own = |branch: Branch| own_remote_branch(&branch, &branches, &remotes);
        assert_eq!(
            own(branch("feat", Some("origin/feat"))).map(|remote| remote.name()),
            Some("origin/feat".to_owned())
        );
        assert_eq!(own(branch("feat", Some("origin/main"))), None);
        assert_eq!(own(branch("gone", Some("origin/gone"))), None);
        assert_eq!(own(branch("feat", None)), None);
    }

    #[test]
    fn detached_heads_and_missing_remotes_cannot_push() {
        let commit: CommitId = "0123456789abcdef0123456789abcdef01234567".parse().unwrap();
        assert_eq!(
            push_target(Some(&Head::Detached(commit)), &[], &[remote("origin")]),
            Err(PushTargetError::NoBranch)
        );
        assert_eq!(
            push_target(None, &[], &[remote("origin")]),
            Err(PushTargetError::NoBranch)
        );
        assert_eq!(
            push_target(Some(&head("main")), &[branch("main", None)], &[]),
            Err(PushTargetError::NoRemote)
        );
    }
}
