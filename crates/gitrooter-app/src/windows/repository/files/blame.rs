use std::sync::Arc;

use gitrooter_git::{Blame, BlameCommit};

use crate::FileViewMode;
use crate::diff_view::{highlight_lines, line_columns};
use crate::model_index::count;
use crate::windows::repository::Command;
use crate::windows::repository::files::{FileTarget, FilesView};

const MAX_COLOURED_LINES: usize = 20_000;

impl FilesView {
    pub(super) fn clear_blame(&self) {
        self.blame_requests.outdate();
        self.blame_loaded.set(false);
        self.blame_rows.replace(Arc::new(Blame::default()));
        self.ui(|ui| {
            ui.set_blame_loading(false);
            ui.set_blame_title("".into());
            ui.set_blame_message("".into());
            ui.set_blame_scroll(0.0);
        });
    }

    pub(super) fn current_blame_scroll(&self) -> f32 {
        self.ui(|ui| ui.get_blame_scroll())
    }

    pub(super) fn load_blame(&self) {
        self.ui(|ui| ui.set_blame_loading(true));
        if self.blame_running.get() {
            self.blame_again.set(true);
            return;
        }
        let Some(target) = self.target() else {
            return;
        };
        self.blame_running.set(true);
        self.blame_again.set(false);
        let request = self.blame_requests.current();
        let repository = Arc::clone(&self.workspace.repository);
        let weak = self.this.clone();
        self.workspace.spawn_result(
            move || repository.blame(&target.folder, target.revision.as_ref(), &target.path),
            move |result| {
                let Some(view) = weak.upgrade() else {
                    return;
                };
                view.blame_running.set(false);
                if request.is_latest() {
                    let result =
                        result.unwrap_or_else(|error| Err(crate::tasks::task_failure(&error)));
                    view.blame_arrived(result);
                }
                if view.blame_again.replace(false) || !request.is_latest() {
                    view.reload_blame();
                }
            },
        );
    }

    fn reload_blame(&self) {
        if self.mode() == FileViewMode::Blame || self.blame_loaded.get() {
            self.load_blame();
        }
    }

    fn blame_arrived(&self, result: gitrooter_git::Result<Blame>) {
        let first = !self.blame_loaded.replace(true);
        self.ui(|ui| ui.set_blame_loading(false));
        let blame = match result {
            Ok(blame) if blame.is_binary => {
                self.show_no_blame("Binary file", "Blame works line by line, so only for text.");
                return;
            }
            Ok(blame) if blame.lines.is_empty() => {
                self.show_no_blame("Empty file", "There are no lines to show.");
                return;
            }
            Ok(blame) => Arc::new(blame),
            Err(error) => {
                tracing::warn!(%error, "could not blame a file");
                self.show_no_blame(
                    "Blame is not available",
                    "Git could not tell who changed these lines. A new file has no blame until it is committed.",
                );
                return;
            }
        };
        if self.blame_rows.shows(&blame) {
            return;
        }
        self.blame_rows.replace(Arc::clone(&blame));
        let columns = blame
            .lines
            .iter()
            .map(|line| line_columns(&line.text))
            .max();
        self.ui(|ui| {
            ui.set_max_columns(count(columns.unwrap_or_default()));
            if first {
                ui.set_blame_scroll(self.blame_scroll.replace(0.0));
            }
        });
        self.colour_blame(blame);
    }

    fn show_no_blame(&self, title: &str, message: &str) {
        self.blame_rows.replace(Arc::new(Blame::default()));
        self.ui(|ui| {
            ui.set_blame_title(title.into());
            ui.set_blame_message(message.into());
        });
    }

    fn colour_blame(&self, blame: Arc<Blame>) {
        let Some(target) = self.target() else {
            return;
        };
        if blame.lines.len() > MAX_COLOURED_LINES {
            return;
        }
        let weak = self.this.clone();
        self.workspace.spawn(
            move || {
                let lines: Vec<&str> = blame.lines.iter().map(|line| line.text.as_str()).collect();
                let spans = highlight_lines(&target.path, &lines);
                (blame, spans)
            },
            move |(blame, spans)| {
                if let Some(view) = weak.upgrade() {
                    view.blame_rows.colour(&blame, spans);
                }
            },
        );
    }

    pub(super) fn show_line_commit(&self, row: usize) {
        if let Some(id) = self.blame_rows.commit(row).and_then(|commit| commit.id) {
            self.show_commit(id);
        }
    }

    pub(super) fn line_action(&self, row: usize, action: &str) -> Option<String> {
        let BlameCommit { id, previous, .. } = self.blame_rows.commit(row)?;
        match action {
            "file-history" => self.show_commit(id?),
            "history" => {
                let id = id?;
                self.workspace.request(Command::ShowCommit(id));
            }
            "before" => {
                let (revision, path) = previous?;
                let target = FileTarget {
                    folder: self.target()?.folder,
                    revision: Some(revision),
                    path,
                };
                self.visit(target, FileViewMode::Blame);
            }
            "copy-sha" => return Some(id?.to_string()),
            _ => {}
        }
        None
    }
}
