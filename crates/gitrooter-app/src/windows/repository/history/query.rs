use gitrooter_git::{Branch, LogQuery, Tag};

use crate::natural_order::natural_order;

pub const ALL_BRANCHES: &str = "All branches";
pub const CURRENT_BRANCH: &str = "Current branch";
const FIXED_SCOPES: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Scope {
    #[default]
    All,
    Current,
    Branch(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryFilter {
    pub scope: Scope,
    pub show_remotes: bool,
    pub search: String,
}

impl Default for HistoryFilter {
    fn default() -> HistoryFilter {
        HistoryFilter {
            scope: Scope::All,
            show_remotes: true,
            search: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RefSource<'a> {
    pub branches: &'a [Branch],
    pub tags: &'a [Tag],
    pub detached: bool,
}

impl HistoryFilter {
    pub fn start(&self, refs: RefSource<'_>) -> Option<Vec<String>> {
        match &self.scope {
            Scope::All if self.show_remotes => Some(Vec::new()),
            Scope::All => {
                let mut start: Vec<String> = refs
                    .branches
                    .iter()
                    .filter(|branch| branch.is_local)
                    .map(|branch| branch.full_ref.clone())
                    .chain(
                        refs.tags
                            .iter()
                            .map(|tag| format!("refs/tags/{}", tag.name)),
                    )
                    .collect();
                if refs.detached {
                    start.push("HEAD".to_owned());
                }
                (!start.is_empty()).then_some(start)
            }
            Scope::Current => Some(vec!["HEAD".to_owned()]),
            Scope::Branch(name) => Some(vec![format!("refs/heads/{name}")]),
        }
    }

    pub fn query(&self, start: Vec<String>, skip: usize, limit: usize) -> LogQuery {
        let search = self.search.trim();
        LogQuery {
            start,
            skip,
            limit,
            path: None,
            search: (!search.is_empty()).then(|| search.to_owned()),
        }
    }

    pub fn is_searching(&self) -> bool {
        !self.search.trim().is_empty()
    }
}

pub fn local_branch_names(branches: &[Branch]) -> Vec<String> {
    let mut names: Vec<String> = branches
        .iter()
        .filter(|branch| branch.is_local)
        .map(|branch| branch.name.clone())
        .collect();
    names.sort_by(|left, right| natural_order(left, right));
    names
}

pub fn scope_items(branch_names: &[String]) -> Vec<String> {
    [ALL_BRANCHES.to_owned(), CURRENT_BRANCH.to_owned()]
        .into_iter()
        .chain(branch_names.iter().cloned())
        .collect()
}

pub fn scope_named(name: &str) -> Scope {
    match name {
        ALL_BRANCHES => Scope::All,
        CURRENT_BRANCH => Scope::Current,
        name => Scope::Branch(name.to_owned()),
    }
}

pub fn matching_scopes(branch_names: &[String], filter: &str) -> Vec<String> {
    let filter = filter.trim().to_lowercase();
    scope_items(branch_names)
        .into_iter()
        .filter(|item| item.to_lowercase().contains(&filter))
        .collect()
}

pub fn scope_index(scope: &Scope, branch_names: &[String]) -> Option<usize> {
    match scope {
        Scope::All => Some(0),
        Scope::Current => Some(1),
        Scope::Branch(name) => branch_names
            .iter()
            .position(|candidate| candidate == name)
            .map(|position| position + FIXED_SCOPES),
    }
}

#[cfg(test)]
mod tests {
    use gitrooter_git::CommitId;

    use super::*;

    fn branch(name: &str, is_local: bool) -> Branch {
        let full_ref = if is_local {
            format!("refs/heads/{name}")
        } else {
            format!("refs/remotes/{name}")
        };
        Branch {
            name: name.to_owned(),
            full_ref,
            is_local,
            is_head: false,
            target: "0123456789abcdef0123456789abcdef01234567"
                .parse::<CommitId>()
                .unwrap(),
            upstream: None,
            ahead: 0,
            behind: 0,
            worktree_path: None,
        }
    }

    fn tag(name: &str) -> Tag {
        Tag {
            name: name.to_owned(),
            target: "0123456789abcdef0123456789abcdef01234567"
                .parse::<CommitId>()
                .unwrap(),
            is_annotated: false,
            message: None,
            time: None,
        }
    }

    #[test]
    fn all_branches_with_remotes_walks_every_ref() {
        let filter = HistoryFilter::default();
        let refs = RefSource {
            branches: &[branch("main", true)],
            tags: &[],
            detached: false,
        };
        assert_eq!(filter.start(refs), Some(Vec::new()));
    }

    #[test]
    fn hiding_remotes_lists_local_branches_tags_and_a_detached_head() {
        let filter = HistoryFilter {
            show_remotes: false,
            ..HistoryFilter::default()
        };
        let branches = [branch("main", true), branch("origin/main", false)];
        let tags = [tag("v1.0")];
        let refs = RefSource {
            branches: &branches,
            tags: &tags,
            detached: true,
        };
        assert_eq!(
            filter.start(refs).unwrap(),
            ["refs/heads/main", "refs/tags/v1.0", "HEAD"]
        );
        let empty = RefSource {
            branches: &[],
            tags: &[],
            detached: false,
        };
        assert_eq!(filter.start(empty), None);
    }

    #[test]
    fn current_and_chosen_branch_scopes_start_at_one_ref() {
        let refs = RefSource {
            branches: &[],
            tags: &[],
            detached: false,
        };
        let current = HistoryFilter {
            scope: Scope::Current,
            ..HistoryFilter::default()
        };
        assert_eq!(current.start(refs).unwrap(), ["HEAD"]);
        let chosen = HistoryFilter {
            scope: Scope::Branch("feature/x".to_owned()),
            show_remotes: false,
            ..HistoryFilter::default()
        };
        assert_eq!(chosen.start(refs).unwrap(), ["refs/heads/feature/x"]);
    }

    #[test]
    fn queries_carry_paging_and_a_trimmed_search() {
        let filter = HistoryFilter {
            search: "  fix parser ".to_owned(),
            ..HistoryFilter::default()
        };
        let query = filter.query(vec!["HEAD".to_owned()], 500, 500);
        assert_eq!(query.start, ["HEAD"]);
        assert_eq!(query.skip, 500);
        assert_eq!(query.limit, 500);
        assert_eq!(query.search.as_deref(), Some("fix parser"));
        assert!(filter.is_searching());
        let blank = HistoryFilter {
            search: "   ".to_owned(),
            ..HistoryFilter::default()
        };
        assert_eq!(blank.query(Vec::new(), 0, 10).search, None);
        assert!(!blank.is_searching());
    }

    #[test]
    fn scopes_map_to_menu_items_and_back() {
        let names = local_branch_names(&[
            branch("main", true),
            branch("Develop", true),
            branch("origin/main", false),
        ]);
        assert_eq!(names, ["Develop", "main"]);
        assert_eq!(
            scope_items(&names),
            [ALL_BRANCHES, CURRENT_BRANCH, "Develop", "main"]
        );
        assert_eq!(scope_named("All branches"), Scope::All);
        assert_eq!(scope_named("Current branch"), Scope::Current);
        assert_eq!(scope_named("main"), Scope::Branch("main".to_owned()));
        assert_eq!(matching_scopes(&names, " MAI"), ["main"]);
        assert_eq!(matching_scopes(&names, ""), scope_items(&names));
        assert!(matching_scopes(&names, "zzz").is_empty());
        assert_eq!(
            scope_index(&Scope::Branch("main".to_owned()), &names),
            Some(3)
        );
        assert_eq!(scope_index(&Scope::Branch("gone".to_owned()), &names), None);
        assert_eq!(scope_index(&Scope::Current, &names), Some(1));
    }
}
