use std::fs;
use std::time::UNIX_EPOCH;

use gitrooter_git::{Head, Operation, RepositoryPaths, WorktreeState};

use crate::model_index::count;
use crate::relative_time::{now_seconds, relative_time};
use crate::windows::repository::RepositoryController;
use crate::windows::repository::ref_tree::RefTreeData;
use crate::windows::repository::title::{head_label, operation_label, window_title};

impl RepositoryController {
    pub(super) fn refresh(&self) {
        let snapshot = self.workspace.snapshot();
        let head = snapshot.info.as_ref().map(|info| &info.head);
        self.workspace
            .window
            .set_window_title(window_title(&self.workspace.name.borrow(), head).into());
        self.workspace
            .window
            .set_branch_label(head.map(head_label).unwrap_or_default().into());
        self.workspace
            .window
            .set_has_branch(matches!(head, Some(Head::Branch(_))));
        let operation = snapshot
            .info
            .as_ref()
            .map_or(Operation::None, |info| info.operation);
        self.workspace
            .window
            .set_operation(operation_label(operation).into());
        self.workspace
            .window
            .set_operation_can_continue(operation != Operation::Bisect);
        self.workspace.window.set_operation_can_skip(matches!(
            operation,
            Operation::Rebase | Operation::CherryPick | Operation::Revert | Operation::PatchSeries
        ));
        self.workspace
            .window
            .set_operation_conflicts(count(snapshot.conflict_count()));
        let (ahead, behind) = snapshot.ahead_behind();
        self.workspace.window.set_ahead(count(ahead));
        self.workspace.window.set_behind(count(behind));
        self.workspace
            .window
            .set_upstream(snapshot.upstream().unwrap_or_default().into());
        self.workspace.window.set_changed_files(count(
            snapshot
                .status
                .as_ref()
                .map_or(0, |status| status.files.len()),
        ));
        let window = &self.workspace.window;
        window.set_worktree_count(count(snapshot.worktrees.as_ref().map_or(0, |worktrees| {
            worktrees
                .iter()
                .filter(|worktree| worktree.state == WorktreeState::Ok)
                .count()
        })));
        window.set_stash_count(count(snapshot.stashes.as_ref().map_or(0, Vec::len)));
        window.set_pull_request_count(count(self.pull_requests.open_count()));
        window.set_sync_text(
            sync_text(
                matches!(head, Some(Head::Branch(_))),
                snapshot.upstream(),
                (ahead, behind),
                last_fetch(&self.workspace.paths),
                now_seconds(),
            )
            .into(),
        );
        let pull_requests = self.pull_requests.branch_numbers();
        let data = RefTreeData {
            branches: snapshot.branches.as_deref(),
            remotes: snapshot.remotes.as_deref(),
            tags: snapshot.tags.as_deref(),
            pull_requests: &pull_requests,
        };
        self.ref_panel.show(&data);
    }
}

fn last_fetch(paths: &RepositoryPaths) -> Option<i64> {
    [&paths.git_dir, &paths.common_dir]
        .into_iter()
        .filter_map(|dir| fs::metadata(dir.join("FETCH_HEAD")).ok()?.modified().ok())
        .max()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
}

fn sync_text(
    on_branch: bool,
    upstream: Option<&str>,
    (ahead, behind): (usize, usize),
    fetched: Option<i64>,
    now: i64,
) -> String {
    let position = match upstream {
        _ if !on_branch => String::new(),
        None => "not published".to_owned(),
        Some(_) => match (ahead, behind) {
            (0, 0) => "up to date".to_owned(),
            (ahead, 0) => format!("{ahead} to push"),
            (0, behind) => format!("{behind} to pull"),
            (ahead, behind) => format!("{ahead} to push, {behind} to pull"),
        },
    };
    let fetched = fetched.map(|then| format!("fetched {}", relative_time(now, then)));
    std::iter::once(position)
        .filter(|position| !position.is_empty())
        .chain(fetched)
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_of_the_branch_is_told_in_words() {
        let text = |upstream, counts, fetched| sync_text(true, upstream, counts, fetched, 600);
        let upstream = Some("origin/main");
        assert_eq!(text(None, (0, 0), None), "not published");
        assert_eq!(text(upstream, (0, 0), None), "up to date");
        assert_eq!(
            text(upstream, (2, 0), Some(360)),
            "2 to push · fetched 4 minutes ago"
        );
        assert_eq!(text(upstream, (2, 1), None), "2 to push, 1 to pull");
        assert_eq!(sync_text(false, None, (0, 0), None, 0), "");
        assert_eq!(
            sync_text(false, None, (0, 0), Some(0), 3600),
            "fetched 1 hour ago"
        );
    }
}
