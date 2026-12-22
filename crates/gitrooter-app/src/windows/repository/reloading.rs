use std::rc::Rc;
use std::sync::Arc;

use crate::tasks::task_failure;
use crate::windows::repository::reload::{ReloadKind, ReloadSet};
use crate::windows::repository::snapshot::{self, load};
use crate::windows::repository::{RELOAD, RepositoryController, failure_notice};

impl RepositoryController {
    pub fn reload(self: &Rc<Self>, kind: ReloadKind) {
        if self.reloads.request(kind) {
            self.start_reload(kind);
        }
    }

    pub fn reload_set(self: &Rc<Self>, kinds: ReloadSet) {
        for kind in kinds.iter() {
            self.reload(kind);
        }
    }

    pub fn reload_all(self: &Rc<Self>) {
        self.reload_set(ReloadSet::all());
    }

    fn start_reload(self: &Rc<Self>, kind: ReloadKind) {
        let repository = Arc::clone(&self.workspace.repository);
        let weak = Rc::downgrade(self);
        self.workspace.spawn_result(
            move || load(&repository, kind),
            move |result| {
                if let Some(controller) = weak.upgrade() {
                    let result = result.unwrap_or_else(|error| Err(task_failure(&error)));
                    controller.reload_finished(kind, result);
                }
            },
        );
    }

    fn reload_finished(
        self: &Rc<Self>,
        kind: ReloadKind,
        result: gitrooter_git::Result<snapshot::Loaded>,
    ) {
        match result {
            Ok(loaded) => {
                self.workspace.snapshot.borrow_mut().apply(loaded);
                if self.reloads.recovered(kind) {
                    self.workspace.toasts.dismiss_reports_of(RELOAD);
                }
            }
            Err(error) => {
                tracing::warn!(%error, ?kind, "could not reload repository data");
                if self.reloads.failed(kind) {
                    self.workspace.toasts.error(
                        "Could not refresh the repository",
                        &failure_notice(RELOAD, &error).message,
                        "",
                    );
                    self.workspace.toasts.mark_newest_as_report_of(RELOAD);
                }
            }
        }
        self.note_first_load(kind);
        if kind == ReloadKind::Worktrees {
            self.sync_watches();
        }
        self.refresh();
        for view in self.views() {
            view.on_reloaded(kind);
        }
        if self.reloads.finish(kind) {
            self.start_reload(kind);
        }
    }

    fn note_first_load(&self, kind: ReloadKind) {
        let Some(loaded) = self.reloads.first_load(kind) else {
            return;
        };
        let elapsed = self.opened_at.elapsed().as_millis();
        tracing::info!(?kind, elapsed_ms = elapsed, "repository data arrived");
        if loaded == ReloadSet::all() {
            tracing::info!(elapsed_ms = elapsed, "repository window fully loaded");
        }
    }
}
