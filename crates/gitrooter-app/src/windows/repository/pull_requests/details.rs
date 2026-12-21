use std::rc::Rc;
use std::time::Duration;

use gitrooter_git::{CancelFlag, CommitId, Diff, DiffRequest, DiffTarget};
use gitrooter_github::{
    CheckState, MergeStatus, PullRequest, PullRequestDetails, PullRequestState, Result,
};
use slint::{Model, TimerMode};
use tokio::sync::mpsc::unbounded_channel;

use crate::markdown::{is_web_address, markdown_blocks};
use crate::model_index::count;
use crate::path_display::folder_name;
use crate::relative_time::now_seconds;
use crate::requests::Request;
use crate::tasks::task_failure;
use crate::windows::repository::failure_notice;
use crate::windows::repository::model_sync::sync_model;
use crate::windows::repository::pull_requests::PullRequestsView;
use crate::windows::repository::pull_requests::related::related;
use crate::windows::repository::pull_requests::rows::{
    check_item, checks_summary, comment_item, commit_item, header, merge_look, number_view,
    related_item, reviewer_item,
};
use crate::windows::system_open::open_address;
use crate::{CheckItem, PullRequestTab, RelatedPullRequestItem};

const FEW_CHECKS: usize = 6;
const SELECT_DELAY: Duration = Duration::from_millis(150);
const MERGE_STATUS_DELAY: Duration = Duration::from_secs(4);

impl PullRequestsView {
    pub(super) fn select(&self, number: u64) {
        if self.selected.get() == Some(number) {
            return;
        }
        self.clear_selection();
        self.selected.set(Some(number));
        self.ui(|ui| ui.set_details_loading(true));
        self.load_details_after(SELECT_DELAY);
        self.render_details();
    }

    pub(super) fn reveal(&self, number: u64) {
        let hidden = !self.rows.iter().any(|row| is_number(row.number, number));
        if hidden {
            self.filter.borrow_mut().clear();
            self.ui(|ui| ui.set_filter("".into()));
            if self.shown().iter().all(|shown| shown.number != number) {
                self.scope.set(crate::PullRequestScope::Local);
            }
            self.render();
        }
        self.select(number);
        self.reveal_row(number);
    }

    fn reveal_row(&self, number: u64) {
        let position = self
            .rows
            .iter()
            .position(|row| is_number(row.number, number));
        if let Some(position) = position {
            self.ui(|ui| {
                ui.set_reveal_index(count(position));
                ui.set_reveal_serial(ui.get_reveal_serial().wrapping_add(1));
            });
        }
    }

    pub(super) fn move_selection(&self, rows: i32) {
        if self.tab.get() == PullRequestTab::Commits {
            let selected = self.commit_position().unwrap_or_default();
            self.select_commit(moved(selected, rows, self.commits.row_count()));
            return;
        }
        let selected = self.selected.get();
        let position = self
            .rows
            .iter()
            .position(|row| selected.is_some_and(|number| is_number(row.number, number)));
        let next = position.map_or(0, |position| moved(position, rows, self.rows.row_count()));
        let number = self
            .rows
            .row_data(next)
            .and_then(|row| u64::try_from(row.number).ok());
        if let Some(number) = number {
            self.select(number);
            self.reveal_row(number);
        }
    }

    pub(super) fn clear_selection(&self) {
        self.selected.set(None);
        *self.details.borrow_mut() = None;
        self.details_requests.outdate();
        self.details_timer.stop();
        self.merge_asked_again.set(false);
        self.all_checks.set(false);
        *self.selected_commit.borrow_mut() = None;
        self.commits.set_vec(Vec::new());
        self.comments.set_vec(Vec::new());
        self.clear_diff();
        self.ui(|ui| {
            ui.set_details_loading(false);
            ui.set_details_error("".into());
            ui.set_selected_commit(-1);
        });
        self.render_details();
    }

    pub(super) fn select_tab(&self, tab: PullRequestTab) {
        self.tab.set(tab);
        self.ui(|ui| ui.set_tab(tab));
        self.load_diff();
    }

    fn load_details_after(&self, delay: Duration) {
        let weak = self.controller.clone();
        self.details_timer
            .start(TimerMode::SingleShot, delay, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.pull_requests.load_details();
                }
            });
    }

    pub(super) fn load_details(&self) {
        let (Some(remote), Some(number)) = (self.remote(), self.selected.get()) else {
            return;
        };
        let request = self.details_requests.start();
        self.ui(|ui| ui.set_details_loading(true));
        self.ask_github(
            async move |client| {
                client
                    .pull_request_details(&remote.repository, number)
                    .await
            },
            move |view, result| {
                if request.is_latest() {
                    view.details_arrived(result);
                }
            },
        );
    }

    fn details_arrived(&self, result: Result<PullRequestDetails>) {
        let ready = self.details.borrow().is_some();
        self.ui(|ui| ui.set_details_loading(false));
        let details = match result {
            Ok(details) => details,
            Err(error) => {
                tracing::warn!(%error, "could not load a pull request");
                if ready {
                    if let Some(controller) = self.controller.upgrade() {
                        controller.toasts().error(
                            "Could not refresh the pull request",
                            &error.to_string(),
                            "",
                        );
                    }
                } else {
                    self.ui(|ui| ui.set_details_error(error.to_string().into()));
                }
                return;
            }
        };
        if details.merge_status == MergeStatus::Unknown
            && details.summary.state == PullRequestState::Open
            && !self.merge_asked_again.replace(true)
        {
            self.load_details_after(MERGE_STATUS_DELAY);
        }
        if self.details.borrow().as_ref() == Some(&details) {
            return;
        }
        for listing in [&self.open, &self.local, &self.closed] {
            listing.replace(&details.summary);
        }
        let now = now_seconds();
        let comments = details
            .comments
            .iter()
            .map(|comment| comment_item(comment, now));
        self.comments.set_vec(comments.collect::<Vec<_>>());
        let commits = details
            .commits
            .iter()
            .map(|commit| commit_item(commit, now))
            .collect();
        sync_model(&self.commits, commits);
        self.ui(|ui| {
            ui.set_details_error("".into());
            ui.set_body(markdown_blocks(&details.body));
            ui.set_has_older_comments(details.has_older_comments);
        });
        *self.details.borrow_mut() = Some(details);
        self.settle_commit();
        self.render();
        self.load_diff();
    }

    pub(super) fn show_all_checks(&self) {
        self.all_checks.set(true);
        self.render_details();
    }

    pub(super) fn render_details(&self) {
        let details = self.details.borrow();
        let selected = self.selected.get();
        let summary = details
            .as_ref()
            .map(|details| Rc::new(details.summary.clone()))
            .or_else(|| self.find(selected?));
        self.ui(|ui| {
            ui.set_selected_number(selected.map_or(-1, number_view));
            ui.set_has_selection(summary.is_some());
            ui.set_details_ready(details.is_some());
        });
        let Some(summary) = summary else {
            return;
        };
        let commits = details.as_ref().map_or(0, |details| details.total_commits);
        self.ui(|ui| ui.set_header(header(&summary, commits, now_seconds())));
        self.render_related(&summary);
        self.render_local(&summary);
        let Some(details) = details.as_ref() else {
            return;
        };
        let (title, detail, tone) = merge_look(details);
        sync_model(
            &self.reviewers,
            details.reviewers.iter().map(reviewer_item).collect(),
        );
        let all: Vec<CheckItem> = details.checks.iter().map(check_item).collect();
        let important = details
            .checks
            .iter()
            .filter(|check| matches!(check.state, CheckState::Failed | CheckState::Running))
            .count();
        let shown = if self.all_checks.get() {
            all.len()
        } else {
            important.max(FEW_CHECKS).min(all.len())
        };
        let hidden = all.len() - shown;
        sync_model(&self.checks, all.into_iter().take(shown).collect());
        self.ui(|ui| {
            ui.set_merge_title(title.into());
            ui.set_merge_detail(detail.into());
            ui.set_merge_tone(tone);
            ui.set_checks_hidden(count(hidden));
            ui.set_checks_summary(checks_summary(details).into());
        });
    }

    fn render_related(&self, summary: &PullRequest) {
        let all = self.all();
        let all: Vec<&PullRequest> = all.iter().map(Rc::as_ref).collect();
        let default_branch = self.default_branch.borrow();
        let items: Vec<RelatedPullRequestItem> = related(summary, &all, default_branch.as_deref())
            .iter()
            .map(|related| related_item(related, &self.worktree_name(related.pull_request)))
            .collect();
        sync_model(&self.related, items);
        let compared = all
            .iter()
            .filter(|other| other.state == PullRequestState::Open)
            .count();
        let notice = if compared < self.open.total() {
            format!(
                "Compared with {compared} of {} open ones",
                self.open.total()
            )
        } else {
            String::new()
        };
        self.ui(|ui| ui.set_related_notice(notice.into()));
    }

    fn render_local(&self, summary: &PullRequest) {
        let branch = self.local_branch_of(summary);
        let status = branch.as_ref().map(|branch| {
            if branch.commit.as_str() == summary.head_commit {
                "Same commit as the pull request"
            } else {
                "Differs from the pull request"
            }
        });
        let worktree = branch.as_ref().and_then(|branch| branch.worktree.as_ref());
        let worktree = worktree.map(|path| folder_name(path)).unwrap_or_default();
        self.ui(|ui| {
            ui.set_local_branch(branch.map(|branch| branch.name).unwrap_or_default().into());
            ui.set_local_status(status.unwrap_or_default().into());
            ui.set_local_worktree(worktree.into());
        });
    }

    pub(super) fn show_worktree(&self) {
        let path = self
            .selected
            .get()
            .and_then(|number| self.find(number))
            .and_then(|pull_request| self.worktree_of(&pull_request));
        if let (Some(controller), Some(path)) = (self.controller.upgrade(), path) {
            controller.show_worktree(&path);
        }
    }

    pub(super) fn open_link(&self, address: &str) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        if !is_web_address(address) {
            controller.toasts().info("Link not opened", address);
            return;
        }
        if let Err(error) = open_address(address) {
            controller
                .toasts()
                .error("Could not open the browser", &error.to_string(), "");
        }
    }

    fn commit_position(&self) -> Option<usize> {
        let details = self.details.borrow();
        let selected = self.selected_commit.borrow();
        details
            .as_ref()?
            .commits
            .iter()
            .position(|commit| Some(&commit.id) == selected.as_ref())
    }

    fn settle_commit(&self) {
        match self.commit_position() {
            Some(position) => self.ui(|ui| ui.set_selected_commit(count(position))),
            None => self.mark_commit(0),
        }
    }

    fn mark_commit(&self, position: usize) {
        let id = self
            .details
            .borrow()
            .as_ref()
            .and_then(|details| details.commits.get(position))
            .map(|commit| commit.id.clone());
        let shown = if id.is_some() { count(position) } else { -1 };
        *self.selected_commit.borrow_mut() = id;
        self.ui(|ui| ui.set_selected_commit(shown));
    }

    pub(super) fn select_commit(&self, position: usize) {
        self.mark_commit(position);
        self.load_diff();
    }

    fn clear_diff(&self) {
        self.stop_diff();
        *self.shown_diff.borrow_mut() = None;
        self.diff.clear();
        self.diff.set_loading(false);
        self.diff.scroll_to(0.0, 0.0);
    }

    fn stop_diff(&self) {
        self.diff_requests.outdate();
        self.diff_cancel.borrow().cancel();
    }

    pub(super) fn load_diff(&self) {
        let (Some(controller), Some(remote)) = (self.controller.upgrade(), self.remote()) else {
            return;
        };
        let details = self.details.borrow();
        let Some(details) = details.as_ref() else {
            return;
        };
        let head = &details.summary.head_commit;
        let base = &details.base_commit;
        let target = match self.tab.get() {
            PullRequestTab::Overview => return,
            PullRequestTab::Files => DiffTarget::Range {
                base: base.clone(),
                head: head.clone(),
            },
            PullRequestTab::Commits => {
                let selected = self.selected_commit.borrow();
                match selected.as_ref().and_then(|id| id.parse().ok()) {
                    Some(commit) => DiffTarget::Commit(commit),
                    None => return,
                }
            }
        };
        if self.shown_diff.borrow().as_ref() != Some(&target) {
            self.clear_diff();
            *self.shown_diff.borrow_mut() = Some(target.clone());
        }
        self.stop_diff();
        let current = self.diff_requests.start();
        let cancel = CancelFlag::new();
        *self.diff_cancel.borrow_mut() = cancel.clone();
        self.diff.set_loading(true);
        let request = DiffRequest {
            context_lines: self.diff.context_lines(),
            ignore_whitespace: self.diff.ignore_whitespace(),
            ..DiffRequest::new(target)
        };
        let commits: Vec<CommitId> = [head, base]
            .into_iter()
            .filter_map(|id| id.parse().ok())
            .collect();
        let (sender, _) = unbounded_channel();
        let silent = controller.repository().without_prompts();
        let action = controller.git_action_context(&silent, cancel, sender);
        let weak = self.controller.clone();
        controller.spawn_result(
            move || {
                let repository = action.repository();
                if !repository.has_commits(&commits)? {
                    let credential = action.credential_for_remote(&remote.remote);
                    repository.fetch_commits(
                        &remote.remote,
                        &commits,
                        credential.as_ref(),
                        |_| {},
                    )?;
                }
                repository.diff(&request)
            },
            move |result| {
                if let Some(controller) = weak.upgrade() {
                    let result = result.unwrap_or_else(|error| Err(task_failure(&error)));
                    controller.pull_requests.diff_arrived(&current, result);
                }
            },
        );
    }

    fn diff_arrived(&self, request: &Request, result: gitrooter_git::Result<Diff>) {
        if !request.is_latest() {
            return;
        }
        match result {
            Ok(diff) => {
                self.diff.show(diff);
                self.diff
                    .set_empty("No changes", "Git reports no changes here.");
            }
            Err(error) => {
                tracing::warn!(%error, "could not load a pull request's diff");
                self.diff.clear();
                self.diff.set_loading(false);
                self.diff.set_empty(
                    "Could not load the changes",
                    &failure_notice("Diff", &error).message,
                );
            }
        }
    }

    pub(super) fn open_diff_file(&self, file: usize) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let folder = self
            .details
            .borrow()
            .as_ref()
            .and_then(|details| self.worktree_of(&details.summary))
            .unwrap_or_else(|| controller.work_dir());
        controller.open_diff_file(&folder, self.diff.file_path(file));
    }

    pub(super) fn show_file_history(&self, file: usize) {
        let revision = match self.shown_diff.borrow().as_ref() {
            Some(DiffTarget::Commit(commit)) => Some(commit.clone()),
            Some(DiffTarget::Range { head, .. }) => head.parse().ok(),
            _ => None,
        };
        if let Some(controller) = self.controller.upgrade() {
            let path = self.diff.file_path(file);
            controller.show_diff_file_history(&controller.work_dir(), revision, path);
        }
    }
}

fn is_number(shown: i32, number: u64) -> bool {
    shown == number_view(number)
}

fn moved(position: usize, by: i32, length: usize) -> usize {
    let step = usize::try_from(by.unsigned_abs()).unwrap_or_default();
    let next = if by < 0 {
        position.saturating_sub(step)
    } else {
        position.saturating_add(step)
    };
    next.min(length.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::moved;

    #[test]
    fn moving_stops_at_both_ends() {
        assert_eq!(moved(0, -1, 3), 0);
        assert_eq!(moved(0, 1, 3), 1);
        assert_eq!(moved(2, 1, 3), 2);
        assert_eq!(moved(0, 1, 0), 0);
    }
}
