use std::rc::Rc;

use gitrooter_git::{Branch, Remote};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::model_index::{count, index};
use crate::relative_time::{now_seconds, relative_time_short};
use crate::windows::repository::RepositoryController;
use crate::windows::repository::handlers::{handler0, handler1};
use crate::windows::repository::sync_target::split_remote;
use crate::{BranchSwitcherState, SwitcherRow, WorkspaceTab};

fn heading(text: &str) -> SwitcherRow {
    SwitcherRow {
        text: text.into(),
        heading: true,
        ..SwitcherRow::default()
    }
}

fn branch_row(branch: &Branch, now: i64) -> SwitcherRow {
    let elsewhere = branch
        .worktree_path
        .as_deref()
        .filter(|_| !branch.is_head)
        .and_then(|path| path.file_name());
    let detail = match elsewhere {
        Some(worktree) => format!("open in {}", worktree.to_string_lossy()),
        None if branch.is_head => "current".to_owned(),
        None => relative_time_short(now, branch.committed_at),
    };
    SwitcherRow {
        id: branch.full_ref.as_str().into(),
        text: branch.name.as_str().into(),
        detail: detail.into(),
        heading: false,
        current: branch.is_head,
        remote: !branch.is_local,
    }
}

fn switcher_rows(
    branches: &[Branch],
    remotes: &[Remote],
    filter: &str,
    now: i64,
) -> Vec<SwitcherRow> {
    let filter = filter.trim().to_lowercase();
    let has_local = |name: &str| {
        let own = split_remote(name, remotes).map_or(name, |(_, own)| own);
        branches
            .iter()
            .any(|branch| branch.is_local && branch.name == own)
    };
    let mut shown: Vec<&Branch> = branches
        .iter()
        .filter(|branch| branch.name.to_lowercase().contains(&filter))
        .filter(|branch| branch.is_local || !has_local(&branch.name))
        .collect();
    shown.sort_by_key(|branch| (!branch.is_head, -branch.committed_at));
    let mut rows = Vec::new();
    for (title, local) in [("Local", true), ("Remote", false)] {
        let mut group = shown
            .iter()
            .filter(|branch| branch.is_local == local)
            .peekable();
        if group.peek().is_some() {
            rows.push(heading(title));
            rows.extend(group.map(|branch| branch_row(branch, now)));
        }
    }
    rows
}

pub fn first_choice(rows: &[SwitcherRow]) -> Option<usize> {
    let selectable = |row: &SwitcherRow| !row.heading;
    rows.iter()
        .position(|row| selectable(row) && !row.current)
        .or_else(|| rows.iter().position(selectable))
}

pub fn next_choice(rows: &[SwitcherRow], selected: usize, forward: bool) -> Option<usize> {
    let selectable = |index: &usize| rows.get(*index).is_some_and(|row| !row.heading);
    if forward {
        (selected + 1..rows.len()).find(selectable)
    } else {
        (0..selected).rev().find(selectable)
    }
}

impl RepositoryController {
    pub(in crate::windows::repository) fn bind_branch_switcher(self: &Rc<Self>) {
        let this = &Rc::downgrade(self);
        let ui = self.workspace.window.global::<BranchSwitcherState>();
        ui.on_opened(handler0(this, |controller| controller.fill_switcher("")));
        ui.on_filter_edited(handler1(this, |controller, text: SharedString| {
            controller.fill_switcher(&text);
        }));
        ui.on_moved(handler1(this, |controller, delta: i32| {
            let ui = controller.workspace.window.global::<BranchSwitcherState>();
            let rows: Vec<SwitcherRow> = ui.get_rows().iter().collect();
            if let Some(next) = next_choice(&rows, index(ui.get_selected()), delta > 0) {
                ui.set_selected(count(next));
            }
        }));
        ui.on_activated(handler1(this, |controller, id: SharedString| {
            controller.branch_double_clicked(&id);
        }));
        ui.on_create_requested(handler0(this, |controller| controller.open_create_branch()));
        ui.on_all_requested(handler0(this, |controller| {
            controller.select_tab(WorkspaceTab::Branches);
        }));
    }

    fn fill_switcher(&self, filter: &str) {
        let rows = {
            let snapshot = self.workspace.snapshot();
            switcher_rows(
                snapshot.branches.as_deref().unwrap_or_default(),
                snapshot.remotes.as_deref().unwrap_or_default(),
                filter,
                now_seconds(),
            )
        };
        let ui = self.workspace.window.global::<BranchSwitcherState>();
        ui.set_selected(first_choice(&rows).map_or(-1, count));
        ui.set_rows(ModelRc::new(VecModel::from(rows)));
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::windows::repository::sync_target::fixtures::{branch, remote, remote_branch};

    use super::*;

    fn texts(rows: &[SwitcherRow]) -> Vec<&str> {
        rows.iter().map(|row| row.text.as_str()).collect()
    }

    fn branches() -> Vec<Branch> {
        let mut main = branch("main", None);
        main.is_head = true;
        let mut old = branch("old", None);
        old.is_head = false;
        old.committed_at = 10;
        let mut agent = branch("agent", None);
        agent.is_head = false;
        agent.committed_at = 20;
        agent.worktree_path = Some(PathBuf::from("/w/agent-04"));
        vec![
            old,
            main,
            agent,
            remote_branch("origin/main"),
            remote_branch("origin/new"),
        ]
    }

    #[test]
    fn lists_recent_local_branches_before_remote_ones_without_a_local_copy() {
        let rows = switcher_rows(&branches(), &[remote("origin")], "", 60);
        assert_eq!(
            texts(&rows),
            ["Local", "main", "agent", "old", "Remote", "origin/new"]
        );
        assert_eq!(rows[1].detail, "current");
        assert_eq!(rows[2].detail, "open in agent-04");
        assert_eq!(first_choice(&rows), Some(2));
    }

    #[test]
    fn filtering_and_moving_skip_headings() {
        let rows = switcher_rows(&branches(), &[remote("origin")], "N", 60);
        assert_eq!(
            texts(&rows),
            ["Local", "main", "agent", "Remote", "origin/new"]
        );
        assert_eq!(next_choice(&rows, 2, true), Some(4));
        assert_eq!(next_choice(&rows, 4, true), None);
        assert_eq!(next_choice(&rows, 4, false), Some(2));
        assert_eq!(next_choice(&rows, 1, false), None);
        assert!(switcher_rows(&branches(), &[], "zzz", 0).is_empty());
        assert_eq!(first_choice(&[]), None);
    }
}
