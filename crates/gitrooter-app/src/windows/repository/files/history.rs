use std::sync::Arc;

use gitrooter_git::{CommitId, Diff, DiffRequest, DiffTarget, FileCommit, FileHistory};
use slint::Model;

use crate::initials::initials;
use crate::model_index::count;
use crate::relative_time::{now_seconds, relative_time};
use crate::requests::Request;
use crate::windows::repository::files::FilesView;
use crate::windows::repository::history::absolute_date;
use crate::{FileCommitItem, FileViewMode};

const GROWTH: usize = 5;

impl FilesView {
    pub(super) fn clear_history(&self) {
        self.history_requests.outdate();
        self.diff_requests.outdate();
        self.history_loaded.set(false);
        self.commits.borrow_mut().clear();
        self.commit_rows.set_vec(Vec::new());
        self.diff.clear();
        self.ui(|ui| {
            ui.set_selected_commit(-1);
            ui.set_commits_error("".into());
            ui.set_commits_loading(false);
            ui.set_has_more(false);
        });
    }

    pub(super) fn load_history(&self) {
        let (Some(controller), Some(target)) = (self.controller.upgrade(), self.target()) else {
            return;
        };
        let request = self.history_requests.start();
        self.ui(|ui| ui.set_commits_loading(true));
        let repository = Arc::clone(&controller.workspace.repository);
        let limit = self.limit.get();
        let weak = self.controller.clone();
        controller.workspace.spawn(
            move || {
                repository.file_history(
                    &target.folder,
                    target.revision.as_ref(),
                    &target.path,
                    limit,
                )
            },
            move |result| {
                if let Some(controller) = weak.upgrade()
                    && request.is_latest()
                {
                    controller.files.history_arrived(result);
                }
            },
        );
    }

    fn history_arrived(&self, result: gitrooter_git::Result<FileHistory>) {
        self.ui(|ui| ui.set_commits_loading(false));
        let history = match result {
            Ok(history) => history,
            Err(error) => {
                tracing::warn!(%error, "could not load the history of a file");
                self.clear_history();
                self.ui(|ui| ui.set_commits_error(error.to_string().into()));
                return;
            }
        };
        self.history_loaded.set(true);
        self.ui(|ui| {
            ui.set_commits_error("".into());
            ui.set_has_more(history.has_more);
        });
        if *self.commits.borrow() != history.commits {
            let now = now_seconds();
            let rows = history
                .commits
                .iter()
                .map(|commit| commit_item(commit, now));
            self.commit_rows.set_vec(rows.collect::<Vec<_>>());
            *self.commits.borrow_mut() = history.commits;
        }
        self.settle_selection(history.has_more);
    }

    fn settle_selection(&self, has_more: bool) {
        let wanted = self.wanted.borrow().clone();
        if let Some(position) = wanted.as_ref().and_then(|id| self.position_of(id)) {
            self.wanted.borrow_mut().take();
            self.select_commit(position);
            self.reveal();
            return;
        }
        if wanted.is_some() && has_more {
            self.load_more();
            return;
        }
        self.wanted.borrow_mut().take();
        let kept = self.selected.borrow().clone();
        match kept.and_then(|id| self.position_of(&id)) {
            Some(position) => {
                self.ui(|ui| ui.set_selected_commit(count(position)));
            }
            None => self.select_commit(0),
        }
    }

    pub(super) fn load_more(&self) {
        self.limit.set(self.limit.get().saturating_mul(GROWTH));
        self.load_history();
    }

    fn position_of(&self, id: &CommitId) -> Option<usize> {
        self.commits
            .borrow()
            .iter()
            .position(|commit| commit.id == *id)
    }

    fn reveal(&self) {
        self.ui(|ui| ui.set_reveal_serial(ui.get_reveal_serial().wrapping_add(1)));
    }

    pub(super) fn show_commit(&self, id: CommitId) {
        *self.wanted.borrow_mut() = Some(id);
        self.ui(|ui| ui.set_mode(FileViewMode::History));
        if self.history_loaded.get() {
            self.settle_selection(self.ui(|ui| ui.get_has_more()).unwrap_or_default());
        } else {
            self.load_history();
        }
    }

    pub(super) fn select_commit(&self, position: usize) {
        let position = position.min(self.commit_rows.row_count().saturating_sub(1));
        let Some(id) = self
            .commits
            .borrow()
            .get(position)
            .map(|commit| commit.id.clone())
        else {
            return;
        };
        self.ui(|ui| ui.set_selected_commit(count(position)));
        if self.selected.replace(Some(id.clone())) == Some(id) {
            return;
        }
        self.diff.scroll_to(0.0, 0.0);
        self.reveal();
        self.load_diff();
    }

    pub(super) fn load_diff(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let commit = self.selected.borrow().as_ref().and_then(|id| {
            let commits = self.commits.borrow();
            commits.iter().find(|commit| commit.id == *id).cloned()
        });
        let Some(commit) = commit else {
            return;
        };
        let diff_request = DiffRequest {
            target: DiffTarget::Commit(commit.id),
            path: Some(commit.path),
            original_path: commit.previous_path,
            context_lines: self.diff.context_lines(),
            ignore_whitespace: self.diff.ignore_whitespace(),
        };
        let request = self.diff_requests.start();
        self.diff.set_loading(true);
        let repository = Arc::clone(&controller.workspace.repository);
        let weak = self.controller.clone();
        controller.workspace.spawn(
            move || repository.diff(&diff_request),
            move |result| {
                if let Some(controller) = weak.upgrade() {
                    controller.files.diff_arrived(&request, result);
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
                self.diff.set_empty(
                    "No changes",
                    "Only the name or the mode of the file changed.",
                );
            }
            Err(error) => {
                tracing::warn!(%error, "could not load a file's diff");
                self.diff.clear();
                self.diff.set_loading(false);
                self.diff
                    .set_empty("Diff not available", &error.to_string());
            }
        }
    }
}

fn commit_item(commit: &FileCommit, now: i64) -> FileCommitItem {
    FileCommitItem {
        short_id: commit.id.short().into(),
        subject: commit.subject.as_str().into(),
        author: commit.author.name.as_str().into(),
        initials: initials(&commit.author.name, &commit.author.email).into(),
        date: relative_time(now, commit.author.time.seconds).into(),
        date_tooltip: absolute_date(commit.author.time).into(),
        renamed_from: commit.previous_path.clone().unwrap_or_default().into(),
    }
}
