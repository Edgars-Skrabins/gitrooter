use std::collections::HashSet;

use gitrooter_github::{PullRequest, PullRequestState};

const MOST_SHARED: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Relation {
    BuildsOn,
    BuiltOnBy,
    SameBranch,
    SameFiles(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Related<'a> {
    pub pull_request: &'a PullRequest,
    pub relation: Relation,
}

pub fn related<'a>(
    selected: &PullRequest,
    all: &[&'a PullRequest],
    default_branch: Option<&str>,
) -> Vec<Related<'a>> {
    let mut seen = HashSet::from([selected.number]);
    let mut found = Vec::new();
    let mut add = |pull_request: &'a PullRequest, relation: Relation| {
        let new = seen.insert(pull_request.number);
        if new {
            found.push(Related {
                pull_request,
                relation,
            });
        }
        new
    };
    let stacked = |base: &PullRequest, top: &PullRequest| {
        base.state == PullRequestState::Open
            && top.state == PullRequestState::Open
            && !base.is_from_fork
            && base.head_branch == top.base_branch
            && Some(base.head_branch.as_str()) != default_branch
    };
    let mut top = selected;
    while let Some(base) = all.iter().find(|base| stacked(base, top)) {
        if !add(base, Relation::BuildsOn) {
            break;
        }
        top = base;
    }
    let mut bases = vec![selected];
    while let Some(base) = bases.pop() {
        for top in all.iter().filter(|top| stacked(base, top)) {
            if add(top, Relation::BuiltOnBy) {
                bases.push(top);
            }
        }
    }
    for other in all {
        if other.head_owner.is_some()
            && other.head_owner == selected.head_owner
            && other.head_branch == selected.head_branch
        {
            add(other, Relation::SameBranch);
        }
    }
    if selected.state == PullRequestState::Open {
        let paths: HashSet<&String> = selected.paths.iter().collect();
        let mut sharing: Vec<(&'a PullRequest, Vec<String>)> = all
            .iter()
            .filter(|other| other.state == PullRequestState::Open)
            .map(|other| {
                let shared = other.paths.iter().filter(|path| paths.contains(path));
                (*other, shared.cloned().collect())
            })
            .filter(|(_, shared): &(_, Vec<String>)| !shared.is_empty())
            .collect();
        sharing.sort_by_key(|(_, shared)| std::cmp::Reverse(shared.len()));
        let mut left = MOST_SHARED;
        for (other, shared) in sharing {
            if left > 0 && add(other, Relation::SameFiles(shared)) {
                left -= 1;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::repository::pull_requests::fixtures::pull_request;

    fn relations(selected: u64, all: &[PullRequest]) -> Vec<(u64, Relation)> {
        let selected = all.iter().find(|one| one.number == selected).unwrap();
        let all: Vec<&PullRequest> = all.iter().collect();
        related(selected, &all, Some("main"))
            .into_iter()
            .map(|related| (related.pull_request.number, related.relation))
            .collect()
    }

    #[test]
    fn stacks_are_followed_in_both_directions() {
        let all = [
            pull_request(1, "one", "main"),
            pull_request(2, "two", "one"),
            pull_request(3, "three", "two"),
            pull_request(4, "four", "three"),
            pull_request(5, "other", "main"),
        ];
        assert_eq!(
            relations(3, &all),
            [
                (2, Relation::BuildsOn),
                (1, Relation::BuildsOn),
                (4, Relation::BuiltOnBy),
            ]
        );
    }

    #[test]
    fn circles_and_the_default_branch_do_not_make_stacks() {
        let circle = [pull_request(1, "a", "b"), pull_request(2, "b", "a")];
        assert_eq!(relations(1, &circle), [(2, Relation::BuildsOn)]);
        let release = [
            pull_request(1, "main", "release"),
            pull_request(2, "feature", "main"),
        ];
        assert_eq!(relations(2, &release), []);
        let mut fork = pull_request(1, "patch", "main");
        fork.is_from_fork = true;
        assert_eq!(relations(2, &[fork, pull_request(2, "x", "patch")]), []);
    }

    #[test]
    fn the_most_shared_files_come_first() {
        let with = |number, paths: &[&str]| {
            let mut one = pull_request(number, &format!("b{number}"), "main");
            one.paths = paths.iter().map(|path| (*path).to_owned()).collect();
            one
        };
        let mut closed = with(4, &["a", "b"]);
        closed.state = PullRequestState::Closed;
        let all = [
            with(1, &["a", "b", "c"]),
            with(2, &["a", "z"]),
            with(3, &["b", "c"]),
            closed,
            with(5, &["z"]),
        ];
        let shared = |paths: &[&str]| {
            Relation::SameFiles(paths.iter().map(|path| (*path).to_owned()).collect())
        };
        assert_eq!(
            relations(1, &all),
            [(3, shared(&["b", "c"])), (2, shared(&["a"]))]
        );
    }

    #[test]
    fn earlier_pull_requests_of_the_branch_are_found() {
        let mut earlier = pull_request(1, "feature", "main");
        earlier.state = PullRequestState::Merged;
        let mut stranger = pull_request(3, "feature", "main");
        stranger.head_owner = Some("stranger".to_owned());
        let all = [earlier, pull_request(2, "feature", "main"), stranger];
        assert_eq!(relations(2, &all), [(1, Relation::SameBranch)]);
        let mut deleted = [
            pull_request(1, "main", "main"),
            pull_request(2, "main", "main"),
        ];
        deleted
            .iter_mut()
            .for_each(|request| request.head_owner = None);
        assert_eq!(relations(2, &deleted), []);
    }
}
