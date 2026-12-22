use gitrooter_git::{Head, Operation};

use crate::model_index::count;
use crate::relative_time::now_seconds;
use crate::windows::repository::RepositoryController;
use crate::windows::repository::sidebar::{SidebarData, workspace_badges};
use crate::windows::repository::title::{head_label, operation_label, window_title};

impl RepositoryController {
    pub(super) fn refresh(&self) {
        let snapshot = self.snapshot();
        let head = snapshot.info.as_ref().map(|info| &info.head);
        self.window
            .set_window_title(window_title(&self.entry.display_name, head).into());
        self.window
            .set_branch_label(head.map(head_label).unwrap_or_default().into());
        self.window
            .set_has_branch(matches!(head, Some(Head::Branch(_))));
        let operation = snapshot
            .info
            .as_ref()
            .map_or(Operation::None, |info| info.operation);
        self.window.set_operation(operation_label(operation).into());
        self.window
            .set_operation_can_continue(operation != Operation::Bisect);
        self.window.set_operation_can_skip(matches!(
            operation,
            Operation::Rebase | Operation::CherryPick | Operation::Revert
        ));
        self.window
            .set_operation_conflicts(count(snapshot.conflict_count()));
        let (ahead, behind) = snapshot.ahead_behind();
        self.window.set_ahead(count(ahead));
        self.window.set_behind(count(behind));
        self.window
            .set_upstream(snapshot.upstream().unwrap_or_default().into());
        self.window.set_changed_files(count(
            snapshot
                .status
                .as_ref()
                .map_or(0, |status| status.files.len()),
        ));
        let badges = workspace_badges(
            ahead,
            snapshot.status.as_ref(),
            snapshot.worktrees.as_deref(),
            self.pull_requests.open_count(),
        );
        let pull_requests = self.pull_requests.branch_numbers();
        let data = SidebarData {
            badges: &badges,
            branches: snapshot.branches.as_deref(),
            remotes: snapshot.remotes.as_deref(),
            tags: snapshot.tags.as_deref(),
            stashes: snapshot.stashes.as_deref(),
            pull_requests: &pull_requests,
            now: now_seconds(),
        };
        self.sidebar.show(&data);
    }
}
