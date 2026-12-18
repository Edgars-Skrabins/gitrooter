use gitrooter_git::{Branch, Remote};

use crate::windows::repository::sidebar::ahead_behind_text;
use crate::windows::repository::sync_target::{DEFAULT_REMOTE, split_remote};

pub fn default_remote(upstream: Option<&str>, remotes: &[Remote]) -> usize {
    let wanted = upstream
        .and_then(|upstream| split_remote(upstream, remotes))
        .map_or(DEFAULT_REMOTE, |(remote, _)| remote);
    remotes
        .iter()
        .position(|remote| remote.name == wanted)
        .unwrap_or(0)
}

pub fn remote_branches(remote: &str, remotes: &[Remote], branches: &[Branch]) -> Vec<String> {
    branches
        .iter()
        .filter(|branch| !branch.is_local)
        .filter_map(|branch| split_remote(&branch.name, remotes))
        .filter(|(owner, _)| *owner == remote)
        .map(|(_, name)| name.to_owned())
        .collect()
}

pub fn default_pull_branch(
    current: &str,
    upstream: Option<&str>,
    remote: &str,
    choices: &[String],
) -> usize {
    let tracked = choices
        .iter()
        .position(|choice| upstream == Some(format!("{remote}/{choice}").as_str()));
    tracked
        .or_else(|| choices.iter().position(|choice| choice == current))
        .unwrap_or(0)
}

pub fn push_note(branch: &Branch) -> String {
    let Some(upstream) = &branch.upstream else {
        return format!("{} has no upstream yet.", branch.name);
    };
    let counts = ahead_behind_text(branch.ahead, branch.behind);
    if counts.is_empty() {
        format!("{} tracks {upstream}.", branch.name)
    } else {
        format!("{} tracks {upstream} ({counts}).", branch.name)
    }
}

#[cfg(test)]
mod tests {
    use crate::windows::repository::sync_target::fixtures::{branch, remote, remote_branch};

    use super::*;

    #[test]
    fn the_upstream_remote_is_preselected_then_origin() {
        let remotes = [remote("fork"), remote("origin"), remote("fork/team")];
        assert_eq!(default_remote(Some("fork/team/main"), &remotes), 2);
        assert_eq!(default_remote(Some("fork/main"), &remotes), 0);
        assert_eq!(default_remote(None, &remotes), 1);
        assert_eq!(default_remote(None, &[remote("backup")]), 0);
    }

    #[test]
    fn lists_the_branches_of_one_remote() {
        let remotes = [remote("fork"), remote("fork/team")];
        let branches = [
            branch("main", None),
            remote_branch("fork/main"),
            remote_branch("fork/team/feat/x"),
        ];
        assert_eq!(remote_branches("fork", &remotes, &branches), ["main"]);
        assert_eq!(
            remote_branches("fork/team", &remotes, &branches),
            ["feat/x"]
        );
    }

    #[test]
    fn pulls_the_tracked_branch_then_the_same_name() {
        let choices = ["develop".to_owned(), "feat".to_owned(), "main".to_owned()];
        assert_eq!(
            default_pull_branch("feat", Some("origin/main"), "origin", &choices),
            2
        );
        assert_eq!(
            default_pull_branch("feat", Some("origin/main"), "fork", &choices),
            1
        );
        assert_eq!(default_pull_branch("other", None, "origin", &choices), 0);
    }

    #[test]
    fn the_push_note_describes_the_upstream() {
        assert_eq!(
            push_note(&branch("feat", None)),
            "feat has no upstream yet."
        );
        let mut tracked = branch("feat", Some("origin/feat"));
        assert_eq!(push_note(&tracked), "feat tracks origin/feat.");
        tracked.ahead = 2;
        tracked.behind = 1;
        assert_eq!(push_note(&tracked), "feat tracks origin/feat (↑2 ↓1).");
    }
}
