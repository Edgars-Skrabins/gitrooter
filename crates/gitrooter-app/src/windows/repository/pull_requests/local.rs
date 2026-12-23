use std::path::PathBuf;

use gitrooter_git::{Branch, CommitId, Remote};
use gitrooter_github::{PullRequest, PullRequestState, RepositoryName};

use crate::github_address::repository_name;
use crate::windows::repository::ref_tree::owning_remote;

const PREFERRED_REMOTES: [&str; 2] = ["upstream", "origin"];
const OWN_REMOTE: &str = "origin";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubRemote {
    pub remote: String,
    pub repository: RepositoryName,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedBranch {
    pub owner: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalBranch {
    pub name: String,
    pub commit: CommitId,
    pub worktree: Option<PathBuf>,
    pub published: Vec<PublishedBranch>,
}

impl LocalBranch {
    pub fn has(&self, pull_request: &PullRequest) -> bool {
        self.published.iter().any(|published| {
            published.name == pull_request.head_branch
                && pull_request
                    .head_owner
                    .as_ref()
                    .is_some_and(|owner| owner.eq_ignore_ascii_case(&published.owner))
        })
    }

    pub fn main_pull_request<'a>(
        &self,
        pull_requests: impl Iterator<Item = &'a PullRequest>,
    ) -> Option<&'a PullRequest> {
        pull_requests
            .filter(|pull_request| self.has(pull_request))
            .max_by_key(|pull_request| {
                (
                    pull_request.state == PullRequestState::Open,
                    pull_request.created_at,
                )
            })
    }
}

pub fn github_remotes(remotes: &[Remote]) -> Vec<GitHubRemote> {
    let mut found: Vec<GitHubRemote> = Vec::new();
    let mut remotes: Vec<&Remote> = remotes.iter().collect();
    remotes.sort_by_key(|remote| {
        PREFERRED_REMOTES
            .iter()
            .position(|preferred| *preferred == remote.name)
            .unwrap_or(PREFERRED_REMOTES.len())
    });
    for remote in remotes {
        let Some(repository) = remote.fetch_url.as_deref().and_then(repository_name) else {
            continue;
        };
        if !found.iter().any(|known| known.repository == repository) {
            found.push(GitHubRemote {
                remote: remote.name.clone(),
                repository,
            });
        }
    }
    found
}

pub fn local_branches(branches: &[Branch], remotes: &[Remote]) -> Vec<LocalBranch> {
    let owner_of = |remote: &Remote| {
        remote
            .fetch_url
            .as_deref()
            .and_then(repository_name)
            .map(|repository| repository.owner)
    };
    let own = remotes
        .iter()
        .find(|remote| remote.name == OWN_REMOTE)
        .and_then(owner_of)
        .or_else(|| remotes.iter().find_map(owner_of));
    let is_local = |name: &str| {
        branches
            .iter()
            .any(|branch| branch.is_local && branch.name == name)
    };
    let mut found: Vec<LocalBranch> = branches
        .iter()
        .filter(|branch| branch.is_local)
        .map(|branch| {
            let upstream = branch.upstream.as_deref().and_then(|upstream| {
                let remote = owning_remote(remotes, upstream)?;
                let name = upstream[remote.name.len() + 1..].to_owned();
                Some((owner_of(remote)?, name))
            });
            let owner = upstream
                .as_ref()
                .map(|(owner, _)| owner.clone())
                .or_else(|| own.clone());
            let mut published: Vec<PublishedBranch> = owner
                .map(|owner| PublishedBranch {
                    owner,
                    name: branch.name.clone(),
                })
                .into_iter()
                .collect();
            if let Some((owner, name)) = upstream
                && !is_local(&name)
            {
                published.push(PublishedBranch { owner, name });
            }
            LocalBranch {
                name: branch.name.clone(),
                commit: branch.target.clone(),
                worktree: branch.worktree_path.clone(),
                published,
            }
        })
        .collect();
    found.sort_by_key(|branch| branch.worktree.is_none());
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::repository::pull_requests::fixtures::pull_request;

    fn remote(name: &str, url: &str) -> Remote {
        Remote {
            name: name.to_owned(),
            fetch_url: Some(url.to_owned()),
            push_url: None,
            has_own_push_url: false,
        }
    }

    fn branch(name: &str, upstream: Option<&str>) -> Branch {
        Branch {
            name: name.to_owned(),
            full_ref: format!("refs/heads/{name}"),
            is_local: true,
            is_head: false,
            target: "1".repeat(40).parse().unwrap(),
            upstream: upstream.map(str::to_owned),
            ahead: 0,
            behind: 0,
            worktree_path: None,
            committed_at: 0,
        }
    }

    fn fork_remotes() -> Vec<Remote> {
        vec![
            remote("backup", "https://example.com/a/b.git"),
            remote("origin", "git@github.com:me/app.git"),
            remote("upstream", "https://github.com/team/app.git"),
        ]
    }

    fn found(branches: &[Branch], name: &str) -> LocalBranch {
        let found = local_branches(branches, &fork_remotes());
        found
            .into_iter()
            .find(|branch| branch.name == name)
            .unwrap()
    }

    #[test]
    fn the_repository_a_fork_came_from_is_preferred() {
        let names: Vec<String> = github_remotes(&fork_remotes())
            .into_iter()
            .map(|remote| remote.repository.to_string())
            .collect();
        assert_eq!(names, ["team/app", "me/app"]);
    }

    #[test]
    fn branches_match_their_own_owner_only() {
        let main = found(&[branch("main", Some("upstream/main"))], "main");
        let mut request = pull_request(1, "main", "release");
        request.head_owner = Some("Team".to_owned());
        assert!(main.has(&request));
        request.head_owner = Some("stranger".to_owned());
        assert!(!main.has(&request));
        request.head_owner = None;
        assert!(!main.has(&request));
    }

    #[test]
    fn branches_without_an_upstream_belong_to_origin() {
        let feature = found(&[branch("feature", None)], "feature");
        let mut request = pull_request(1, "feature", "main");
        request.head_owner = Some("me".to_owned());
        assert!(feature.has(&request));
    }

    #[test]
    fn a_branch_started_from_main_does_not_take_its_pull_requests() {
        let branches = [
            branch("main", Some("origin/main")),
            branch("agent", Some("origin/main")),
            branch("renamed", Some("origin/other")),
        ];
        let mut request = pull_request(1, "main", "release");
        request.head_owner = Some("me".to_owned());
        assert!(!found(&branches, "agent").has(&request));
        request.head_branch = "agent".to_owned();
        assert!(found(&branches, "agent").has(&request));
        request.head_branch = "other".to_owned();
        assert!(found(&branches, "renamed").has(&request));
    }

    #[test]
    fn an_open_pull_request_wins_over_a_newer_closed_one() {
        let feature = found(&[branch("feature", None)], "feature");
        let mut open = pull_request(1, "feature", "main");
        open.head_owner = Some("me".to_owned());
        let mut merged = open.clone();
        merged.number = 2;
        merged.state = PullRequestState::Merged;
        merged.created_at += jiff::SignedDuration::from_hours(24);
        let all = [merged.clone(), open];
        assert_eq!(feature.main_pull_request(all.iter()).unwrap().number, 1);
        assert_eq!(
            feature.main_pull_request([merged].iter()).unwrap().number,
            2
        );
    }
}
