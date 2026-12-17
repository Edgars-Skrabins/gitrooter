use std::rc::Weak;

use slint::ComponentHandle;

use crate::HistoryViewState;
use crate::windows::WindowController;
use crate::windows::repository::{
    ReloadKind, RepositoryController, RepositorySnapshot, RepositoryView,
};

pub struct HistoryView {
    controller: Weak<RepositoryController>,
}

impl HistoryView {
    pub fn new(controller: Weak<RepositoryController>) -> HistoryView {
        HistoryView { controller }
    }
}

impl RepositoryView for HistoryView {
    fn on_reloaded(&self, kind: ReloadKind) {
        if !matches!(kind, ReloadKind::Branches | ReloadKind::Tags) {
            return;
        }
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let text = summary(&controller.snapshot());
        controller
            .component()
            .global::<HistoryViewState>()
            .set_summary(text.into());
    }
}

fn summary(snapshot: &RepositorySnapshot) -> String {
    let branches = snapshot
        .branches
        .as_deref()
        .map(|branches| branches.iter().filter(|branch| branch.is_local).count());
    match (branches, snapshot.tags.as_deref()) {
        (Some(branches), Some(tags)) => format!("{branches} local branches · {} tags", tags.len()),
        _ => "Loading…".to_owned(),
    }
}
