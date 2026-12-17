use std::rc::Weak;

use slint::ComponentHandle;

use crate::ChangesViewState;
use crate::windows::WindowController;
use crate::windows::repository::{
    ReloadKind, RepositoryController, RepositorySnapshot, RepositoryView,
};

pub struct ChangesView {
    controller: Weak<RepositoryController>,
}

impl ChangesView {
    pub fn new(controller: Weak<RepositoryController>) -> ChangesView {
        ChangesView { controller }
    }
}

impl RepositoryView for ChangesView {
    fn on_reloaded(&self, kind: ReloadKind) {
        if kind != ReloadKind::Status {
            return;
        }
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let text = summary(&controller.snapshot());
        controller
            .component()
            .global::<ChangesViewState>()
            .set_summary(text.into());
    }
}

fn summary(snapshot: &RepositorySnapshot) -> String {
    match snapshot.status.as_ref().map(|status| status.files.len()) {
        None => "Loading…".to_owned(),
        Some(0) => "No local changes".to_owned(),
        Some(1) => "1 changed file".to_owned(),
        Some(count) => format!("{count} changed files"),
    }
}
