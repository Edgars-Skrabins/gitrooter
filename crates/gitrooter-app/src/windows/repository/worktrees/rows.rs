use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::PathBuf;

use gitrooter_git::{Head, Operation, Worktree, WorktreeState, WorktreeSummary};

use crate::model_index::count;
use crate::natural_order::natural_order;
use crate::path_display::{folder_name, middle_truncate};
use crate::relative_time::{relative_time, relative_time_short};
use crate::windows::repository::pull_requests::BranchPullRequest;
use crate::windows::repository::title::head_label;
use crate::{MissingWorktreeItem, Tone, WorktreeActivity, WorktreeListItem};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeEntry {
    pub key: PathBuf,
    pub worktree: Worktree,
    pub summary: Option<WorktreeSummary>,
    pub failed: bool,
}

impl WorktreeEntry {
    pub fn new(key: PathBuf, worktree: Worktree) -> WorktreeEntry {
        WorktreeEntry {
            key,
            worktree,
            summary: None,
            failed: false,
        }
    }

    pub fn name(&self) -> String {
        folder_name(&self.worktree.path)
    }

    pub fn is_missing(&self) -> bool {
        self.worktree.state != WorktreeState::Ok
    }

    pub fn branch_name(&self) -> Option<&str> {
        match &self.worktree.head {
            Some(Head::Branch(name) | Head::Unborn(name)) => Some(name),
            Some(Head::Detached(_)) | None => None,
        }
    }

    pub fn head_text(&self) -> String {
        self.worktree
            .head
            .as_ref()
            .map_or_else(|| UNKNOWN_HEAD.to_owned(), head_label)
    }

    pub fn last_activity(&self) -> Option<i64> {
        self.summary
            .as_ref()
            .and_then(|summary| summary.last_modified)
            .or(self.worktree.last_modified)
            .map(|time| time.seconds)
    }

    fn matches(&self, filter: &str) -> bool {
        if filter.is_empty() {
            return true;
        }
        [
            self.name(),
            self.head_text(),
            self.worktree.path.display().to_string(),
        ]
        .iter()
        .any(|text| text.to_lowercase().contains(filter))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    #[default]
    Activity,
    Name,
    Branch,
}

impl SortOrder {
    pub fn from_index(index: i32) -> SortOrder {
        match index {
            1 => SortOrder::Name,
            2 => SortOrder::Branch,
            _ => SortOrder::Activity,
        }
    }
}

const UNKNOWN_HEAD: &str = "unknown";
const ACTIVE_SECONDS: i64 = 5 * 60;

pub struct RowContext<'a> {
    pub now: i64,
    pub path_chars: usize,
    pub pulsing: &'a HashSet<PathBuf>,
}

pub fn visible_entries<'a>(
    entries: &'a [WorktreeEntry],
    sort: SortOrder,
    filter: &str,
    now: i64,
) -> Vec<&'a WorktreeEntry> {
    let filter = filter.trim().to_lowercase();
    let mut visible: Vec<&WorktreeEntry> = entries
        .iter()
        .filter(|entry| !entry.is_missing() && entry.matches(&filter))
        .collect();
    visible.sort_by(|left, right| compare(left, right, sort, now));
    visible
}

pub fn missing_entries<'a>(entries: &'a [WorktreeEntry], filter: &str) -> Vec<&'a WorktreeEntry> {
    let filter = filter.trim().to_lowercase();
    entries
        .iter()
        .filter(|entry| entry.is_missing() && entry.matches(&filter))
        .collect()
}

fn settled_activity(entry: &WorktreeEntry, now: i64) -> i64 {
    let activity = entry.last_activity().unwrap_or(i64::MIN);
    if activity > now - ACTIVE_SECONDS {
        i64::MAX
    } else {
        activity
    }
}

pub fn any_moved(folders: &[PathBuf]) -> bool {
    folders.iter().any(|folder| !folder.join(".git").exists())
}

fn compare(left: &WorktreeEntry, right: &WorktreeEntry, sort: SortOrder, now: i64) -> Ordering {
    let main_first = right.worktree.is_main.cmp(&left.worktree.is_main);
    let by_name = || natural_order(&left.name(), &right.name());
    let order = match sort {
        SortOrder::Activity => settled_activity(right, now).cmp(&settled_activity(left, now)),
        SortOrder::Name => Ordering::Equal,
        SortOrder::Branch => {
            let detached = |entry: &WorktreeEntry| entry.branch_name().is_none();
            detached(left)
                .cmp(&detached(right))
                .then_with(|| natural_order(&left.head_text(), &right.head_text()))
        }
    };
    main_first.then(order).then_with(by_name)
}

fn changes_text(summary: &WorktreeSummary) -> String {
    let conflicts = if summary.conflicted == 1 {
        "conflict"
    } else {
        "conflicts"
    };
    [
        (summary.conflicted, conflicts),
        (summary.staged, "staged"),
        (summary.unstaged, "modified"),
        (summary.untracked, "new"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, kind)| format!("{count} {kind}"))
    .collect::<Vec<_>>()
    .join(", ")
}

fn ahead_behind_counts(summary: &WorktreeSummary, branch: Option<&str>) -> String {
    if summary.base_branch.is_none() || summary.base_branch.as_deref() == branch {
        return String::new();
    }
    match (summary.base_ahead, summary.base_behind) {
        (0, 0) => String::new(),
        (ahead, 0) => format!("↑{ahead}"),
        (0, behind) => format!("↓{behind}"),
        (ahead, behind) => format!("↑{ahead} ↓{behind}"),
    }
}

fn tooltip(entry: &WorktreeEntry, changes: &str, counts: &str) -> String {
    let base = entry
        .summary
        .as_ref()
        .and_then(|summary| summary.base_branch.as_deref())
        .filter(|_| !counts.is_empty())
        .map(|base| format!("{counts} compared with {base}"));
    [
        Some(entry.worktree.path.display().to_string()),
        Some(changes.to_owned()).filter(|changes| !changes.is_empty()),
        base,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n")
}

pub fn operation_text(operation: Operation) -> &'static str {
    match operation {
        Operation::None => "",
        Operation::Merge => "merging",
        Operation::Rebase => "rebasing",
        Operation::CherryPick => "cherry-picking",
        Operation::Revert => "reverting",
        Operation::Bisect => "bisecting",
        Operation::PatchSeries => "applying patches",
    }
}

fn activity_state(summary: Option<&WorktreeSummary>) -> WorktreeActivity {
    match summary {
        Some(summary) if summary.conflicted > 0 || summary.operation != Operation::None => {
            WorktreeActivity::Conflicted
        }
        Some(summary) if summary.staged + summary.unstaged + summary.untracked > 0 => {
            WorktreeActivity::Changed
        }
        _ => WorktreeActivity::Clean,
    }
}

pub fn list_item(entry: &WorktreeEntry, context: &RowContext) -> WorktreeListItem {
    let worktree = &entry.worktree;
    let summary = entry.summary.as_ref();
    let path = worktree.path.display().to_string();
    let activity = entry.last_activity();
    let changes = worktree
        .problem
        .clone()
        .or_else(|| summary.map(changes_text))
        .unwrap_or_default();
    let counts = summary
        .map(|summary| ahead_behind_counts(summary, entry.branch_name()))
        .unwrap_or_default();
    let changed = |field: fn(&WorktreeSummary) -> usize| count(summary.map_or(0, field));
    WorktreeListItem {
        id: path.into(),
        name: entry.name().into(),
        branch: entry.head_text().into(),
        detached: entry.branch_name().is_none(),
        staged: changed(|summary| summary.staged),
        unstaged: changed(|summary| summary.unstaged),
        untracked: changed(|summary| summary.untracked),
        conflicts: changed(|summary| summary.conflicted),
        tooltip: tooltip(entry, &changes, &counts).into(),
        changes: changes.into(),
        ahead_behind: counts.into(),
        activity: activity
            .map_or_else(String::new, |then| relative_time_short(context.now, then))
            .into(),
        activity_label: activity
            .map_or_else(String::new, |then| {
                format!("Changed {}", relative_time(context.now, then))
            })
            .into(),
        state: activity_state(summary),
        is_main: worktree.is_main,
        is_current: worktree.is_current,
        locked: worktree.is_locked,
        lock_reason: worktree.lock_reason.clone().unwrap_or_default().into(),
        operation: summary
            .map_or("", |summary| operation_text(summary.operation))
            .into(),
        loaded: summary.is_some() || entry.failed || worktree.problem.is_some(),
        failed: worktree.problem.is_some() || (entry.failed && summary.is_none()),
        pulsing: context.pulsing.contains(&entry.key),
        pull_request: "".into(),
        pull_request_tone: Tone::Neutral,
    }
}

pub fn with_pull_request(
    item: WorktreeListItem,
    pull_request: Option<BranchPullRequest>,
) -> WorktreeListItem {
    let Some(pull_request) = pull_request else {
        return item;
    };
    WorktreeListItem {
        pull_request: format!("#{}", pull_request.number).into(),
        pull_request_tone: pull_request.tone,
        tooltip: format!(
            "{}\nPull request #{}: {} ({})",
            item.tooltip,
            pull_request.number,
            pull_request.title,
            pull_request.state.to_lowercase()
        )
        .into(),
        ..item
    }
}

pub fn missing_item(entry: &WorktreeEntry, context: &RowContext) -> MissingWorktreeItem {
    let worktree = &entry.worktree;
    let path = worktree.path.display().to_string();
    MissingWorktreeItem {
        id: path.clone().into(),
        name: entry.name().into(),
        path: middle_truncate(&path, missing_path_chars(context.path_chars)).into(),
        full_path: path.into(),
        locked: worktree.is_locked,
        can_prune: can_prune(worktree),
    }
}

fn missing_path_chars(path_chars: usize) -> usize {
    path_chars * 3 / 5
}

pub fn can_prune(worktree: &Worktree) -> bool {
    !worktree.is_main
        && !worktree.is_locked
        && worktree.is_prunable
        && worktree.state == WorktreeState::Missing
}

#[cfg(test)]
mod tests {
    use gitrooter_git::{CommitId, Timestamp};

    use super::*;

    fn worktree(path: &str, head: Head, modified: i64) -> Worktree {
        Worktree {
            path: PathBuf::from(path),
            is_main: false,
            is_current: false,
            head: Some(head),
            problem: None,
            head_commit: None,
            is_bare: false,
            is_locked: false,
            lock_reason: None,
            is_prunable: false,
            prunable_reason: None,
            state: WorktreeState::Ok,
            last_modified: Some(Timestamp {
                seconds: modified,
                offset_seconds: 0,
            }),
        }
    }

    fn branch(name: &str) -> Head {
        Head::Branch(name.to_owned())
    }

    fn detached() -> Head {
        Head::Detached(
            "3f2a91c0123456789abcdef0123456789abcdef0"
                .parse::<CommitId>()
                .unwrap(),
        )
    }

    fn entry(path: &str, head: Head, modified: i64) -> WorktreeEntry {
        WorktreeEntry::new(PathBuf::from(path), worktree(path, head, modified))
    }

    fn summary() -> WorktreeSummary {
        WorktreeSummary {
            staged: 0,
            unstaged: 0,
            untracked: 0,
            conflicted: 0,
            upstream: None,
            ahead: 0,
            behind: 0,
            base_branch: Some("develop".to_owned()),
            base_ahead: 0,
            base_behind: 0,
            operation: Operation::None,
            last_modified: None,
        }
    }

    fn names(entries: &[&WorktreeEntry]) -> Vec<String> {
        entries.iter().map(|entry| entry.name()).collect()
    }

    fn sample() -> Vec<WorktreeEntry> {
        let mut main = entry("/r/gitrooter", branch("develop"), 50);
        main.worktree.is_main = true;
        let mut missing = entry("/r/old-spike", branch("spike"), 999);
        missing.worktree.state = WorktreeState::Missing;
        vec![
            entry("/w/Bravo", branch("feat/b"), 300),
            main,
            entry("/w/alpha", branch("zeta"), 100),
            entry("/w/hotfix", detached(), 200),
            missing,
        ]
    }

    #[test]
    fn sorts_by_activity_with_the_main_worktree_first() {
        let entries = sample();
        assert_eq!(
            names(&visible_entries(&entries, SortOrder::Activity, "", 10_000)),
            ["gitrooter", "Bravo", "hotfix", "alpha"]
        );
    }

    #[test]
    fn recently_active_worktrees_keep_a_steady_order() {
        let entries = sample();
        assert_eq!(
            names(&visible_entries(&entries, SortOrder::Activity, "", 450)),
            ["gitrooter", "Bravo", "hotfix", "alpha"]
        );
        assert_eq!(
            names(&visible_entries(&entries, SortOrder::Activity, "", 350)),
            ["gitrooter", "alpha", "Bravo", "hotfix"]
        );
    }

    #[test]
    fn folders_without_a_git_file_have_moved() {
        let dir = tempfile::TempDir::new().unwrap();
        let folder = dir.path().join("linked");
        assert!(any_moved(std::slice::from_ref(&folder)));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(".git"), "gitdir: x").unwrap();
        assert!(!any_moved(&[folder]));
    }

    #[test]
    fn summaries_override_the_commit_time() {
        let mut entries = sample();
        entries[2].summary = Some(WorktreeSummary {
            last_modified: Some(Timestamp {
                seconds: 400,
                offset_seconds: 0,
            }),
            ..summary()
        });
        assert_eq!(
            names(&visible_entries(&entries, SortOrder::Activity, "", 10_000)),
            ["gitrooter", "alpha", "Bravo", "hotfix"]
        );
    }

    #[test]
    fn sorts_by_name_and_by_branch() {
        let entries = sample();
        assert_eq!(
            names(&visible_entries(&entries, SortOrder::Name, "", 10_000)),
            ["gitrooter", "alpha", "Bravo", "hotfix"]
        );
        assert_eq!(
            names(&visible_entries(&entries, SortOrder::Branch, "", 10_000)),
            ["gitrooter", "Bravo", "alpha", "hotfix"]
        );
        assert_eq!(SortOrder::from_index(1), SortOrder::Name);
        assert_eq!(SortOrder::from_index(2), SortOrder::Branch);
        assert_eq!(SortOrder::from_index(-1), SortOrder::Activity);
    }

    #[test]
    fn filters_by_name_branch_and_path() {
        let entries = sample();
        assert_eq!(
            names(&visible_entries(&entries, SortOrder::Name, " BRA", 10_000)),
            ["Bravo"]
        );
        assert_eq!(
            names(&visible_entries(&entries, SortOrder::Name, "zeta", 10_000)),
            ["alpha"]
        );
        assert_eq!(
            names(&visible_entries(&entries, SortOrder::Name, "/w/", 10_000)),
            ["alpha", "Bravo", "hotfix"]
        );
        assert_eq!(
            names(&visible_entries(
                &entries,
                SortOrder::Name,
                "detached at 3f2",
                10_000
            )),
            ["hotfix"]
        );
    }

    #[test]
    fn missing_worktrees_are_listed_separately() {
        let entries = sample();
        assert_eq!(names(&missing_entries(&entries, "")), ["old-spike"]);
        assert!(missing_entries(&entries, "nothing").is_empty());
        let pulsing = HashSet::new();
        let context = RowContext {
            now: 1000,
            path_chars: 80,
            pulsing: &pulsing,
        };
        let item = missing_item(&entries[4], &context);
        assert_eq!(item.name.as_str(), "old-spike");
        assert!(!item.can_prune);
        let mut prunable = entries[4].clone();
        prunable.worktree.is_prunable = true;
        assert!(missing_item(&prunable, &context).can_prune);
        prunable.worktree.is_locked = true;
        let locked = missing_item(&prunable, &context);
        assert!(locked.locked && !locked.can_prune);
    }

    #[test]
    fn changes_name_each_kind_that_is_present() {
        let counts = |conflicted, staged, unstaged, untracked| WorktreeSummary {
            conflicted,
            staged,
            unstaged,
            untracked,
            ..summary()
        };
        assert_eq!(changes_text(&counts(0, 0, 0, 0)), "");
        assert_eq!(
            changes_text(&counts(1, 3, 5, 2)),
            "1 conflict, 3 staged, 5 modified, 2 new"
        );
        assert_eq!(changes_text(&counts(4, 0, 0, 1)), "4 conflicts, 1 new");
    }

    #[test]
    fn ahead_and_behind_are_hidden_on_the_base_branch() {
        let mut counts = summary();
        assert_eq!(ahead_behind_counts(&counts, Some("feat")), "");
        counts.base_ahead = 4;
        assert_eq!(ahead_behind_counts(&counts, Some("feat")), "↑4");
        counts.base_behind = 2;
        assert_eq!(ahead_behind_counts(&counts, None), "↑4 ↓2");
        counts.base_ahead = 0;
        assert_eq!(ahead_behind_counts(&counts, None), "↓2");
        assert_eq!(ahead_behind_counts(&counts, Some("develop")), "");
        counts.base_branch = None;
        assert_eq!(ahead_behind_counts(&counts, None), "");
    }

    #[test]
    fn rows_show_skeletons_until_the_summary_arrives() {
        let mut item_entry = entry("/w/agent-git-read", branch("feat/02-git-read"), 940);
        item_entry.worktree.is_current = true;
        item_entry.worktree.is_locked = true;
        item_entry.worktree.lock_reason = Some("agent running".to_owned());
        let pulsing: HashSet<PathBuf> = [PathBuf::from("/w/agent-git-read")].into();
        let context = RowContext {
            now: 1000,
            path_chars: 80,
            pulsing: &pulsing,
        };
        let pending = list_item(&item_entry, &context);
        assert!(!pending.loaded);
        assert!(pending.pulsing);
        assert_eq!(pending.name.as_str(), "agent-git-read");
        assert_eq!(pending.branch.as_str(), "feat/02-git-read");
        assert_eq!(pending.activity.as_str(), "1m");
        assert_eq!(pending.staged, 0);
        assert_eq!(pending.state, WorktreeActivity::Clean);
        assert!(pending.is_current && pending.locked && !pending.is_main);
        assert_eq!(pending.lock_reason.as_str(), "agent running");

        item_entry.summary = Some(WorktreeSummary {
            staged: 3,
            unstaged: 5,
            untracked: 2,
            base_ahead: 4,
            last_modified: Some(Timestamp {
                seconds: 998,
                offset_seconds: 0,
            }),
            ..summary()
        });
        let loaded = list_item(&item_entry, &context);
        assert!(loaded.loaded);
        assert_eq!(loaded.staged, 3);
        assert_eq!(loaded.unstaged, 5);
        assert_eq!(loaded.untracked, 2);
        assert_eq!(loaded.ahead_behind.as_str(), "↑4");
        assert_eq!(loaded.activity.as_str(), "now");
        assert_eq!(loaded.state, WorktreeActivity::Changed);
    }

    #[test]
    fn rows_mark_detached_heads_conflicts_and_operations() {
        let mut item_entry = entry("/w/hotfix-login", detached(), 0);
        item_entry.summary = Some(WorktreeSummary {
            conflicted: 1,
            operation: Operation::Merge,
            ..summary()
        });
        let pulsing = HashSet::new();
        let context = RowContext {
            now: 3600,
            path_chars: 10,
            pulsing: &pulsing,
        };
        let item = list_item(&item_entry, &context);
        assert!(item.detached);
        assert_eq!(item.branch.as_str(), "detached at 3f2a91c");
        assert_eq!(item.conflicts, 1);
        assert_eq!(item.operation.as_str(), "merging");
        assert_eq!(item.state, WorktreeActivity::Conflicted);
        assert_eq!(item.activity.as_str(), "1h");
        assert!(item.tooltip.starts_with("/w/hotfix-login\n1 conflict"));
        assert!(!item.pulsing);
    }
}
