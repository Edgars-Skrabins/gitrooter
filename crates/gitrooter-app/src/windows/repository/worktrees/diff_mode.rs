use gitrooter_git::Branch;
use gitrooter_store::{WindowState, WorktreeDiffMode as StoredDiffMode};

use crate::natural_order::natural_order;

const FALLBACK_BASE: &str = "main";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffMode {
    #[default]
    Uncommitted,
    Against,
}

impl DiffMode {
    pub fn from_index(index: i32) -> DiffMode {
        if index == 1 {
            DiffMode::Against
        } else {
            DiffMode::Uncommitted
        }
    }

    pub fn index(self) -> i32 {
        match self {
            DiffMode::Uncommitted => 0,
            DiffMode::Against => 1,
        }
    }

    pub fn git_mode(self, base_branch: &str) -> gitrooter_git::WorktreeDiffMode {
        match self {
            DiffMode::Uncommitted => gitrooter_git::WorktreeDiffMode::Uncommitted,
            DiffMode::Against => gitrooter_git::WorktreeDiffMode::Against {
                base_branch: base_branch.to_owned(),
            },
        }
    }
}

pub fn saved_choice(state: &WindowState) -> (DiffMode, Option<String>) {
    let mode = match state.worktree_diff_mode {
        StoredDiffMode::Uncommitted => DiffMode::Uncommitted,
        StoredDiffMode::AgainstBranch => DiffMode::Against,
    };
    (mode, state.worktree_base_branch.clone())
}

pub fn save_mode(state: &mut WindowState, mode: DiffMode) {
    state.worktree_diff_mode = match mode {
        DiffMode::Uncommitted => StoredDiffMode::Uncommitted,
        DiffMode::Against => StoredDiffMode::AgainstBranch,
    };
}

pub fn save_base(state: &mut WindowState, base_branch: Option<&str>) {
    state.worktree_base_branch = base_branch.map(str::to_owned);
}

pub fn branch_choices(branches: &[Branch]) -> Vec<String> {
    let mut sorted: Vec<&Branch> = branches.iter().collect();
    sorted.sort_by(|left, right| {
        right
            .is_local
            .cmp(&left.is_local)
            .then_with(|| natural_order(&left.name, &right.name))
    });
    sorted
        .into_iter()
        .map(|branch| branch.name.clone())
        .collect()
}

pub fn filter_choices(choices: &[String], filter: &str) -> Vec<String> {
    let filter = filter.trim().to_lowercase();
    choices
        .iter()
        .filter(|choice| filter.is_empty() || choice.to_lowercase().contains(&filter))
        .cloned()
        .collect()
}

pub fn resolve_base(
    saved: Option<&str>,
    default: Option<&str>,
    choices: Option<&[String]>,
) -> String {
    let exists = |name: &str| choices.is_none_or(|choices| choices.iter().any(|c| c == name));
    saved
        .filter(|name| exists(name))
        .or(default.filter(|name| exists(name)))
        .or_else(|| {
            choices
                .and_then(|choices| choices.first())
                .map(String::as_str)
        })
        .or(default)
        .unwrap_or(FALLBACK_BASE)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use gitrooter_git::CommitId;
    use gitrooter_store::{StorePaths, WindowStates};
    use tempfile::TempDir;
    use uuid::Uuid;

    use super::*;

    fn branch(name: &str, is_local: bool) -> Branch {
        Branch {
            name: name.to_owned(),
            full_ref: String::new(),
            is_local,
            is_head: false,
            target: "0123456789abcdef0123456789abcdef01234567"
                .parse::<CommitId>()
                .unwrap(),
            upstream: None,
            ahead: 0,
            behind: 0,
            worktree_path: None,
            committed_at: 0,
        }
    }

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn modes_map_to_segments_and_git_modes() {
        for mode in [DiffMode::Uncommitted, DiffMode::Against] {
            assert_eq!(DiffMode::from_index(mode.index()), mode);
        }
        assert_eq!(DiffMode::from_index(7), DiffMode::Uncommitted);
        assert_eq!(
            DiffMode::Uncommitted.git_mode("develop"),
            gitrooter_git::WorktreeDiffMode::Uncommitted
        );
        assert_eq!(
            DiffMode::Against.git_mode("develop"),
            gitrooter_git::WorktreeDiffMode::Against {
                base_branch: "develop".to_owned()
            }
        );
    }

    #[test]
    fn the_choice_survives_a_window_state_round_trip() {
        let mut state = WindowState::default();
        assert_eq!(saved_choice(&state), (DiffMode::Uncommitted, None));
        save_mode(&mut state, DiffMode::Against);
        save_base(&mut state, Some("origin/develop"));
        let dir = TempDir::new().unwrap();
        let paths = StorePaths::new(dir.path().join("config"), dir.path().join("data"));
        let id = Uuid::new_v4();
        let mut states = WindowStates::default();
        states.set(id, state.clone());
        states.save(&paths).unwrap();
        let loaded = WindowStates::load(&paths).unwrap().value;
        assert_eq!(
            saved_choice(loaded.get(id).unwrap()),
            (DiffMode::Against, Some("origin/develop".to_owned()))
        );
        save_mode(&mut state, DiffMode::Uncommitted);
        assert_eq!(state.worktree_diff_mode, StoredDiffMode::Uncommitted);
    }

    #[test]
    fn choices_list_local_branches_before_remote_ones() {
        let branches = [
            branch("origin/main", false),
            branch("main", true),
            branch("develop", true),
        ];
        assert_eq!(
            branch_choices(&branches),
            names(&["develop", "main", "origin/main"])
        );
        assert_eq!(
            filter_choices(&branch_choices(&branches), " MAIN"),
            names(&["main", "origin/main"])
        );
        assert_eq!(filter_choices(&names(&["a", "b"]), ""), names(&["a", "b"]));
    }

    #[test]
    fn the_base_prefers_the_saved_branch_then_the_default() {
        let choices = names(&["main", "develop"]);
        assert_eq!(
            resolve_base(Some("develop"), Some("main"), Some(&choices)),
            "develop"
        );
        assert_eq!(
            resolve_base(Some("gone"), Some("main"), Some(&choices)),
            "main"
        );
        assert_eq!(resolve_base(None, Some("trunk"), Some(&choices)), "main");
        assert_eq!(resolve_base(Some("gone"), None, None), "gone");
        assert_eq!(resolve_base(None, Some("trunk"), None), "trunk");
        assert_eq!(resolve_base(None, None, Some(&[][..])), FALLBACK_BASE);
    }
}
