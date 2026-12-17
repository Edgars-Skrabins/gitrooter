use std::rc::Weak;

use slint::ComponentHandle;

use crate::WorktreesViewState;
use crate::windows::WindowController;
use crate::windows::repository::{
    ReloadKind, RepositoryController, RepositorySnapshot, RepositoryView,
};

pub struct WorktreesView {
    controller: Weak<RepositoryController>,
}

impl WorktreesView {
    pub fn new(controller: Weak<RepositoryController>) -> WorktreesView {
        WorktreesView { controller }
    }
}

impl RepositoryView for WorktreesView {
    fn on_reloaded(&self, kind: ReloadKind) {
        if kind != ReloadKind::Worktrees {
            return;
        }
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let text = summary(&controller.snapshot());
        controller
            .component()
            .global::<WorktreesViewState>()
            .set_summary(text.into());
    }
}

fn summary(snapshot: &RepositorySnapshot) -> String {
    match snapshot.worktrees.as_ref().map(Vec::len) {
        None => "Loading…".to_owned(),
        Some(1) => "1 worktree".to_owned(),
        Some(count) => format!("{count} worktrees"),
    }
}
