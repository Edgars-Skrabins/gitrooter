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
    if let Some(remote) = upstream.and_then(|upstream| remote_of(upstream, remotes)) {
        return Ok(PushTarget {
            remote: remote.name.clone(),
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

pub fn pull_remote(upstream: Option<&str>, remotes: &[Remote]) -> Option<String> {
    upstream
        .and_then(|upstream| remote_of(upstream, remotes))
        .map(|remote| remote.name.clone())
}

fn remote_of<'a>(upstream: &str, remotes: &'a [Remote]) -> Option<&'a Remote> {
    remotes
        .iter()
        .filter(|remote| {
            upstream
                .strip_prefix(remote.name.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|remote| remote.name.len())
}

#[cfg(test)]
mod tests {
    use gitrooter_git::CommitId;

    use super::*;

    fn branch(name: &str, upstream: Option<&str>) -> Branch {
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
        }
    }

    fn remote(name: &str) -> Remote {
        Remote {
            name: name.to_owned(),
            fetch_url: None,
            push_url: None,
        }
    }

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
    fn pulls_from_the_upstream_remote() {
        let remotes = [remote("origin"), remote("fork"), remote("fork/team")];
        assert_eq!(
            pull_remote(Some("fork/team/main"), &remotes).as_deref(),
            Some("fork/team")
        );
        assert_eq!(
            pull_remote(Some("origin/main"), &remotes).as_deref(),
            Some("origin")
        );
        assert_eq!(pull_remote(Some("gone/main"), &remotes), None);
        assert_eq!(pull_remote(None, &remotes), None);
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
