use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::{CommitSummary, SkippedFile, WorktreeDiff};

use crate::WorktreeCommitItem;
use crate::relative_time::{now_seconds, relative_time_short};
use crate::requests::Request;
use crate::windows::repository::failure_notice;
use crate::windows::repository::model_sync::sync_model;
use crate::windows::repository::worktrees::WorktreesState;
use crate::windows::repository::worktrees::diff_mode::{DiffMode, save_mode};

const COMMITS_REPORT: &str = "Worktree commits";
const COMMIT_LIMIT: usize = 200;
const SKIPPED_NAMES: usize = 3;

struct DiffRequest {
    path: PathBuf,
    mode: DiffMode,
    base: String,
}

impl WorktreesState {
    pub(super) fn open_diff_file(&self, file: usize) {
        if let (Some(controller), Some(entry)) = (self.controller.upgrade(), self.selected_entry())
        {
            controller
                .workspace
                .open_diff_file(&entry.worktree.path, self.diff.file_path(file));
        }
    }

    pub(super) fn show_file_history(&self, file: usize) {
        if let (Some(controller), Some(entry)) = (self.controller.upgrade(), self.selected_entry())
        {
            let path = self.diff.file_path(file);
            controller
                .workspace
                .show_file_history(&entry.worktree.path, None, path);
        }
    }

    pub(super) fn request_diff(&self, reset: bool) {
        let mut load = self.diff_load.borrow_mut();
        if reset {
            load.requests.outdate();
            self.diff_current.set(false);
        }
        if !self.base_ready.get() || !self.visible() {
            load.stale = true;
            return;
        }
        if load.running {
            load.again = true;
            return;
        }
        drop(load);
        self.start_diff();
    }

    fn start_diff(&self) {
        let (Some(controller), Some(repository), Some(entry)) = (
            self.controller.upgrade(),
            self.repository(),
            self.selected_entry(),
        ) else {
            return;
        };
        let (current, request) = {
            let mut load = self.diff_load.borrow_mut();
            load.running = true;
            load.again = false;
            let request = DiffRequest {
                path: entry.worktree.path.clone(),
                mode: self.mode.get(),
                base: self.base.borrow().clone(),
            };
            (load.requests.current(), request)
        };
        if !self.diff_ready.get() {
            self.diff.set_loading(true);
        }
        let weak = self.this.clone();
        controller.workspace.spawn(
            move || repository.worktree_diff(&request.path, &request.mode.git_mode(&request.base)),
            move |result| {
                if let Some(state) = weak.upgrade() {
                    state.diff_loaded(&current, result);
                }
            },
        );
    }

    fn diff_loaded(&self, request: &Request, result: gitrooter_git::Result<WorktreeDiff>) {
        let again = {
            let mut load = self.diff_load.borrow_mut();
            load.running = false;
            let again = load.again || !request.is_latest();
            load.again = false;
            again
        };
        if request.is_latest() {
            match result {
                Ok(WorktreeDiff { diff, skipped }) => {
                    let unchanged =
                        self.diff_ready.get() && self.shown_diff.borrow().as_deref() == Some(&diff);
                    if !unchanged {
                        let diff = Arc::new(diff);
                        self.diff.show(Arc::clone(&diff));
                        *self.shown_diff.borrow_mut() = Some(diff);
                    }
                    self.diff_ready.set(true);
                    self.diff_current.set(true);
                    self.diff_outdated.set(false);
                    self.diff.set_loading(false);
                    self.ui(|ui| {
                        ui.set_diff_error("".into());
                        ui.set_diff_notice(skipped_text(&skipped).into());
                    });
                }
                Err(error) => {
                    tracing::warn!(%error, "could not load the worktree diff");
                    self.find_moved_worktrees();
                    let reason = failure_notice("Diff", &error).message;
                    self.diff_outdated.set(true);
                    self.diff.set_loading(false);
                    if self.diff_ready.get() && self.diff_current.get() {
                        self.ui(|ui| {
                            ui.set_diff_notice(outdated_text(&reason).into());
                        });
                    } else {
                        self.diff.clear();
                        self.diff_ready.set(false);
                        self.ui(|ui| {
                            ui.set_diff_notice("".into());
                            ui.set_diff_error(reason.into());
                        });
                    }
                }
            }
            self.refresh_detail();
        }
        if again {
            self.request_diff(false);
        }
    }

    pub(super) fn request_commits(&self, reset: bool) {
        let mut load = self.commits_load.borrow_mut();
        if reset {
            load.requests.outdate();
        }
        if self.mode.get() != DiffMode::Against {
            drop(load);
            self.commits.set_vec(Vec::new());
            return;
        }
        if !self.base_ready.get() || !self.visible() {
            load.stale = true;
            return;
        }
        if load.running {
            load.again = true;
            return;
        }
        drop(load);
        self.start_commits();
    }

    fn start_commits(&self) {
        let (Some(controller), Some(repository), Some(entry)) = (
            self.controller.upgrade(),
            self.repository(),
            self.selected_entry(),
        ) else {
            return;
        };
        let current = {
            let mut load = self.commits_load.borrow_mut();
            load.running = true;
            load.again = false;
            load.requests.current()
        };
        let path = entry.worktree.path.clone();
        let base = self.base.borrow().clone();
        self.ui(|ui| ui.set_commits_loading(true));
        let weak = self.this.clone();
        controller.workspace.spawn(
            move || repository.worktree_commits(&path, &base, COMMIT_LIMIT),
            move |result| {
                if let Some(state) = weak.upgrade() {
                    state.commits_loaded(&current, result);
                }
            },
        );
    }

    fn commits_loaded(&self, request: &Request, result: gitrooter_git::Result<Vec<CommitSummary>>) {
        let again = {
            let mut load = self.commits_load.borrow_mut();
            load.running = false;
            let again = load.again || !request.is_latest();
            load.again = false;
            again
        };
        self.ui(|ui| ui.set_commits_loading(false));
        if request.is_latest() {
            let toasts = self
                .controller
                .upgrade()
                .map(|controller| Rc::clone(&controller.workspace.toasts));
            if let Some(toasts) = &toasts {
                toasts.dismiss_reports_of(COMMITS_REPORT);
            }
            match result {
                Ok(commits) => {
                    let now = now_seconds();
                    let items = commits
                        .iter()
                        .map(|commit| commit_item(commit, now))
                        .collect();
                    sync_model(&self.commits, items);
                }
                Err(error) => {
                    tracing::warn!(%error, "could not list the worktree's commits");
                    self.commits.set_vec(Vec::new());
                    if let Some(toasts) = &toasts {
                        toasts.error(
                            "Could not load the worktree's commits",
                            &error.to_string(),
                            "",
                        );
                        toasts.mark_newest_as_report_of(COMMITS_REPORT);
                    }
                }
            }
        }
        if again {
            self.request_commits(false);
        }
    }

    pub(super) fn set_mode(&self, mode: DiffMode) {
        self.ui(|ui| ui.set_diff_mode(mode.index()));
        if self.mode.replace(mode) == mode {
            return;
        }
        if let Some(controller) = self.controller.upgrade() {
            controller
                .workspace
                .update_window_state(|state| save_mode(state, mode));
        }
        self.diff_ready.set(false);
        self.diff.clear();
        self.diff.scroll_to(self.diff.scroll().0, 0.0);
        self.ui(|ui| {
            ui.set_diff_error("".into());
            ui.set_diff_notice("".into());
        });
        self.refresh_detail();
        self.request_diff(true);
        self.request_commits(true);
    }
}

fn commit_item(commit: &CommitSummary, now: i64) -> WorktreeCommitItem {
    WorktreeCommitItem {
        short_id: commit.short_id.as_str().into(),
        subject: commit.subject.as_str().into(),
        author: commit.author_name.as_str().into(),
        when: relative_time_short(now, commit.author_time.seconds).into(),
    }
}

fn skipped_text(skipped: &[SkippedFile]) -> String {
    match skipped {
        [] => String::new(),
        [only] => format!("{} is not shown: {}.", only.path, only.reason),
        [first, ..] => {
            let names: Vec<&str> = skipped
                .iter()
                .take(SKIPPED_NAMES)
                .map(|file| file.path.as_str())
                .collect();
            let more = if skipped.len() > SKIPPED_NAMES {
                ", …"
            } else {
                ""
            };
            format!(
                "{} untracked items are not shown ({}{more}): {}.",
                skipped.len(),
                names.join(", "),
                first.reason
            )
        }
    }
}

fn outdated_text(reason: &str) -> String {
    format!("This diff may be out of date, the last refresh failed: {reason}")
}

#[cfg(test)]
mod tests {
    use gitrooter_git::{CommitId, Timestamp};

    use super::*;

    #[test]
    fn skipped_files_are_named_with_a_reason() {
        let skipped = |path: &str| SkippedFile {
            path: path.to_owned(),
            reason: "no commit yet".to_owned(),
        };
        assert_eq!(skipped_text(&[]), "");
        assert_eq!(
            skipped_text(&[skipped("nested/")]),
            "nested/ is not shown: no commit yet."
        );
        let many: Vec<SkippedFile> = ["a", "b", "c", "d"].map(skipped).into();
        assert_eq!(
            skipped_text(&many),
            "4 untracked items are not shown (a, b, c, …): no commit yet."
        );
        assert!(outdated_text("disk error").ends_with("failed: disk error"));
    }

    #[test]
    fn commits_show_short_ids_and_relative_times() {
        let commit = CommitSummary {
            id: "3f2a91c0123456789abcdef0123456789abcdef0"
                .parse::<CommitId>()
                .unwrap(),
            short_id: "3f2a91c".to_owned(),
            parents: Vec::new(),
            author_name: "Agent".to_owned(),
            author_email: "a@example.com".to_owned(),
            author_time: Timestamp {
                seconds: 1000,
                offset_seconds: 0,
            },
            subject: "added log".to_owned(),
        };
        let item = commit_item(&commit, 1000 + 7200);
        assert_eq!(item.short_id.as_str(), "3f2a91c");
        assert_eq!(item.subject.as_str(), "added log");
        assert_eq!(item.author.as_str(), "Agent");
        assert_eq!(item.when.as_str(), "2h");
    }
}
