use gitrooter_git::{CancelFlag, CommitId, Diff, DiffRequest, DiffTarget, Progress};
use tokio::sync::mpsc::unbounded_channel;

use crate::PullRequestTab;
use crate::requests::Request;
use crate::tasks::{receive_on_ui, task_failure};
use crate::windows::repository::failure_notice;
use crate::windows::repository::pull_requests::PullRequestsView;

const CONNECTING: &str = "Connecting";

impl PullRequestsView {
    pub(super) fn clear_diff(&self) {
        self.stop_diff();
        *self.shown_diff.borrow_mut() = None;
        self.diff.clear();
        self.diff.set_loading(false);
        self.diff.scroll_to(0.0, 0.0);
    }

    fn stop_diff(&self) {
        self.diff_requests.outdate();
        self.diff_cancel.borrow().cancel();
        self.show_diff_progress("", None);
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
        let (sender, receiver) = unbounded_channel();
        let action = controller.workspace.git_action_context(
            &controller.workspace.repository,
            cancel,
            sender,
        );
        let weak = self.controller.clone();
        receive_on_ui(receiver, {
            let (weak, current) = (weak.clone(), current.clone());
            move |progress: Progress| {
                if let Some(controller) = weak.upgrade()
                    && current.is_latest()
                {
                    controller
                        .pull_requests
                        .show_diff_progress(&progress.phase, Some(progress.percent));
                }
            }
        });
        controller.workspace.spawn_result(
            move || {
                let repository = action.repository();
                if !repository.has_commits(&commits)? {
                    action.report(Progress {
                        phase: CONNECTING.to_owned(),
                        percent: 0,
                        message: String::new(),
                    });
                    let credential = action.credential_for_remote(&remote.remote);
                    repository.fetch_commits(
                        &remote.remote,
                        &commits,
                        credential.as_ref(),
                        action.reporter(),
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
        self.show_diff_progress("", None);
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
            .unwrap_or_else(|| controller.workspace.work_dir());
        controller
            .workspace
            .open_diff_file(&folder, self.diff.file_path(file));
    }

    pub(super) fn show_file_history(&self, file: usize) {
        let revision = match self.shown_diff.borrow().as_ref() {
            Some(DiffTarget::Commit(commit)) => Some(commit.clone()),
            Some(DiffTarget::Range { head, .. }) => head.parse().ok(),
            _ => None,
        };
        if let Some(controller) = self.controller.upgrade() {
            let path = self.diff.file_path(file);
            controller.workspace.show_file_history(
                &controller.workspace.work_dir(),
                revision,
                path,
            );
        }
    }

    fn show_diff_progress(&self, phase: &str, percent: Option<u8>) {
        self.ui(|ui| {
            ui.set_diff_progress_text(phase.into());
            ui.set_diff_progress(percent.map_or(0.0, |percent| f32::from(percent) / 100.0));
        });
    }
}
