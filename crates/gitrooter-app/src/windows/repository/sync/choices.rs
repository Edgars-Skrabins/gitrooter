use gitrooter_git::{Branch, Error, ForcePush, Remote};

use crate::windows::repository::ref_tree::ahead_behind_text;
use crate::windows::repository::sync_target::{PushTarget, split_remote};

const BEHIND_REASONS: [&str; 2] = ["fetch first", "non-fast-forward"];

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
) -> Option<usize> {
    let tracked = choices
        .iter()
        .position(|choice| upstream == Some(format!("{remote}/{choice}").as_str()));
    tracked.or_else(|| choices.iter().position(|choice| choice == current))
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

pub fn force_note(push: &ForcePush, remote: &str, branch: &str) -> String {
    let refused = "It is refused if the remote branch has moved since.";
    let Some(commit) = &push.lease.remote else {
        return format!(
            "{remote} has no {branch} as far as this repository knows, so nothing is replaced. The push is refused if the branch exists there after all."
        );
    };
    let short = commit.short();
    match push.dropped {
        0 => format!(
            "A force push replaces {remote}/{branch} at {short}. It has no commits that {branch} lacks, so nothing is dropped. {refused}"
        ),
        count => format!(
            "A force push replaces {remote}/{branch} at {short} and drops {} that {branch} does not have. {refused}",
            commits(count)
        ),
    }
}

pub fn force_confirmation(push: &ForcePush, remote: &str, branch: &str) -> String {
    match push.dropped {
        0 => format!(
            "{branch} on {remote} is replaced with your local branch. No commits are dropped."
        ),
        count => format!(
            "{branch} on {remote} is replaced with your local branch. {} that exist only on {remote}/{branch} are dropped.",
            commits(count)
        ),
    }
}

fn commits(count: usize) -> String {
    if count == 1 {
        "1 commit".to_owned()
    } else {
        format!("{count} commits")
    }
}

pub fn is_behind(error: &Error) -> bool {
    matches!(error, Error::Rejected { reason } if BEHIND_REASONS.contains(&reason.as_str()))
}

pub fn behind_message(target: &PushTarget, current: bool) -> String {
    let PushTarget { remote, branch, .. } = target;
    let pull = if current {
        "Pull them first"
    } else {
        "Check out the branch and pull them first"
    };
    format!(
        "{branch} on {remote} has commits your branch does not have. {pull}, or force push to replace them."
    )
}

#[cfg(test)]
mod tests {
    use gitrooter_git::Lease;

    use crate::windows::repository::sync_target::fixtures::{branch, remote, remote_branch};

    use super::*;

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
            Some(2)
        );
        assert_eq!(
            default_pull_branch("feat", Some("origin/main"), "fork", &choices),
            Some(1)
        );
        assert_eq!(default_pull_branch("other", None, "origin", &choices), None);
    }

    #[test]
    fn the_force_note_counts_the_dropped_commits() {
        let push = |remote: Option<char>, dropped| ForcePush {
            lease: Lease {
                local: "a".repeat(40).parse().unwrap(),
                remote: remote.map(|digit| digit.to_string().repeat(40).parse().unwrap()),
            },
            dropped,
        };
        let note = force_note(&push(Some('b'), 2), "origin", "main");
        assert!(note.contains("origin/main at bbbbbbb"), "{note}");
        assert!(note.contains("drops 2 commits that main"), "{note}");
        let note = force_note(&push(Some('b'), 1), "origin", "main");
        assert!(note.contains("drops 1 commit that main"), "{note}");
        let note = force_note(&push(Some('b'), 0), "origin", "main");
        assert!(note.contains("nothing is dropped"), "{note}");
        let note = force_note(&push(None, 0), "origin", "main");
        assert!(note.contains("nothing is replaced"), "{note}");
        let message = force_confirmation(&push(Some('b'), 3), "origin", "main");
        assert!(message.contains("3 commits that exist only on origin/main"));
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

    #[test]
    fn only_diverged_branches_count_as_behind() {
        let rejected = |reason: &str| Error::Rejected {
            reason: reason.to_owned(),
        };
        assert!(is_behind(&rejected("fetch first")));
        assert!(is_behind(&rejected("non-fast-forward")));
        assert!(!is_behind(&rejected("pre-receive hook declined")));
        assert!(!is_behind(&Error::RemoteChanged));
    }

    #[test]
    fn behind_branches_that_are_not_checked_out_need_a_checkout_to_pull() {
        let target = PushTarget {
            remote: "origin".to_owned(),
            branch: "feat".to_owned(),
            set_upstream: false,
        };
        assert!(behind_message(&target, true).contains("Pull them first"));
        assert!(behind_message(&target, false).contains("Check out the branch"));
    }
}
