use std::path::{Path, PathBuf};
use std::sync::Arc;

use gitrooter_git::{Error, Repository, WorktreeSummary};

use crate::windows::repository::worktrees::WorktreesState;

impl WorktreesState {
    pub(super) fn request_all_summaries(&self) {
        let mut first = self.urgent.take();
        first.extend(self.selected.borrow().clone());
        let keys: Vec<PathBuf> = self
            .entries
            .borrow()
            .iter()
            .filter(|entry| !entry.is_missing())
            .map(|entry| entry.key.clone())
            .collect();
        {
            let mut queue = self.queue.borrow_mut();
            let (first, others): (Vec<PathBuf>, Vec<PathBuf>) =
                keys.into_iter().partition(|key| first.contains(key));
            for key in others {
                queue.request(key);
            }
            for key in first {
                queue.request_first(key);
            }
        }
        self.pump();
    }

    pub(super) fn pump(&self) {
        if !self.base_ready.get() || !self.visible() {
            return;
        }
        let (Some(controller), Some(repository)) = (self.controller.upgrade(), self.repository())
        else {
            return;
        };
        loop {
            let Some(key) = self.queue.borrow_mut().next() else {
                break;
            };
            let path = self
                .entries
                .borrow()
                .iter()
                .find(|entry| entry.key == key)
                .map(|entry| entry.worktree.path.clone());
            let Some(path) = path else {
                self.queue.borrow_mut().finish(&key);
                continue;
            };
            let base = self.base.borrow().clone();
            let repository = Arc::clone(&repository);
            let weak = self.this.clone();
            controller.workspace.spawn(
                move || load_summary(&repository, &path, &base).map(|summary| (summary, base)),
                move |result| {
                    if let Some(state) = weak.upgrade() {
                        state.summary_loaded(key, result);
                    }
                },
            );
        }
    }

    fn summary_loaded(
        &self,
        key: PathBuf,
        result: gitrooter_git::Result<(WorktreeSummary, String)>,
    ) {
        self.queue.borrow_mut().finish(&key);
        let current_base = self.base.borrow().clone();
        let mut failed = false;
        {
            let mut entries = self.entries.borrow_mut();
            if let Some(entry) = entries.iter_mut().find(|entry| entry.key == key) {
                match result {
                    Ok((summary, base)) => {
                        if base == current_base || entry.summary.is_none() {
                            entry.summary = Some(summary);
                            entry.failed = false;
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, path = %key.display(), "could not summarise a worktree");
                        entry.failed = true;
                        failed = true;
                    }
                }
            }
        }
        if failed {
            self.find_moved_worktrees();
        }
        self.refresh_rows();
        if self.selected.borrow().as_ref() == Some(&key) {
            self.refresh_detail();
        }
        self.pump();
    }
}

fn load_summary(
    repository: &Repository,
    path: &Path,
    base: &str,
) -> gitrooter_git::Result<WorktreeSummary> {
    match repository.worktree_summary(path, Some(base)) {
        Err(Error::InvalidRevision { .. }) => repository.worktree_summary(path, None),
        result => result,
    }
}
