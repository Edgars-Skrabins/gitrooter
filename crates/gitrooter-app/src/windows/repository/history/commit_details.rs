use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::{CommitDetails, CommitId, Diff, DiffRequest, DiffTarget};
use slint::{ModelRc, VecModel};

use crate::DiffViewFile;
use crate::model_index::count;
use crate::windows::repository::RepositoryController;
use crate::windows::repository::history::details::{commit_view, file_view};
use crate::windows::repository::history::{DETAILS, HistoryView, Selection, state_of, with_view};

impl HistoryView {
    pub(super) fn load_details(&self, controller: &Rc<RepositoryController>, id: CommitId) {
        let generation = {
            let mut state = self.state.borrow_mut();
            state.details_generation += 1;
            state.details_generation
        };
        state_of(controller).set_details_loading(true);
        let repository = Arc::clone(controller.repository());
        let weak = self.controller.clone();
        controller.spawn(
            move || repository.commit_details(&id),
            move |result| {
                with_view(&weak, |view, controller| {
                    view.details_loaded(controller, generation, result);
                });
            },
        );
    }

    fn details_loaded(
        &self,
        controller: &Rc<RepositoryController>,
        generation: u64,
        result: gitrooter_git::Result<CommitDetails>,
    ) {
        if self.state.borrow().details_generation != generation {
            return;
        }
        let ui = state_of(controller);
        ui.set_details_loading(false);
        let details = match result {
            Ok(details) => details,
            Err(error) => {
                tracing::warn!(%error, "could not load commit details");
                self.clear_details(controller);
                controller
                    .toasts()
                    .error("Could not load the commit", &error.to_string(), "");
                return;
            }
        };
        let row = self
            .rows
            .index_of(&details.id)
            .and_then(|index| self.rows.commit(index));
        ui.set_details(commit_view(
            &details,
            row.as_ref(),
            self.rows.show_remotes(),
        ));
        let files: Vec<DiffViewFile> = details.files.iter().map(file_view).collect();
        let has_files = !files.is_empty();
        ui.set_files(ModelRc::new(VecModel::from(files)));
        ui.set_has_details(true);
        {
            let mut state = self.state.borrow_mut();
            state.details = Some(details);
            state.file = None;
        }
        if has_files {
            self.select_file(controller, 0);
        } else {
            ui.set_selected_file(-1);
            self.show_no_diff("No file changes", "This commit does not change any file.");
        }
    }

    pub(super) fn clear_details(&self, controller: &Rc<RepositoryController>) {
        let ui = state_of(controller);
        {
            let mut state = self.state.borrow_mut();
            state.details_generation += 1;
            state.diff_generation += 1;
            state.details = None;
            state.file = None;
        }
        ui.set_has_details(false);
        ui.set_details_loading(false);
        ui.set_files(ModelRc::default());
        ui.set_selected_file(-1);
        self.show_no_diff("No file selected", "");
    }

    pub(super) fn select_file(&self, controller: &Rc<RepositoryController>, file: i32) {
        let Ok(file) = usize::try_from(file) else {
            return;
        };
        self.state.borrow_mut().file = Some(file);
        state_of(controller).set_selected_file(count(file));
        self.reload_diff(controller);
    }

    pub(super) fn reload_diff(&self, controller: &Rc<RepositoryController>) {
        let (generation, request) = {
            let mut state = self.state.borrow_mut();
            let Some(details) = &state.details else {
                return;
            };
            let Some(file) = state.file.and_then(|file| details.files.get(file)) else {
                return;
            };
            let request = DiffRequest {
                target: DiffTarget::Commit(details.id.clone()),
                path: Some(file.path.clone()),
                context_lines: self.diff.context_lines(),
                ignore_whitespace: self.diff.ignore_whitespace(),
            };
            state.diff_generation += 1;
            (state.diff_generation, request)
        };
        self.diff.set_loading(true);
        let repository = Arc::clone(controller.repository());
        let weak = self.controller.clone();
        controller.spawn(
            move || repository.diff(&request),
            move |result| {
                with_view(&weak, |view, _| {
                    view.diff_loaded(generation, result);
                });
            },
        );
    }

    fn diff_loaded(&self, generation: u64, result: gitrooter_git::Result<Diff>) {
        if self.state.borrow().diff_generation != generation {
            return;
        }
        match result {
            Ok(diff) => {
                self.diff.show(diff);
                self.diff
                    .set_empty("No changes", "Git reports no text changes for this file.");
            }
            Err(error) => {
                tracing::warn!(%error, "could not load the commit diff");
                self.show_no_diff("Diff not available", &error.to_string());
            }
        }
    }

    fn show_no_diff(&self, title: &str, message: &str) {
        self.diff.clear();
        self.diff.set_loading(false);
        self.diff.set_empty(title, message);
    }

    pub(super) fn details_toggled(&self, controller: &Rc<RepositoryController>, visible: bool) {
        controller.save_view_choice(DETAILS, visible);
        if !visible {
            return;
        }
        let selection = self.state.borrow().selection.clone();
        let loaded = self
            .state
            .borrow()
            .details
            .as_ref()
            .map(|details| details.id.clone());
        if let Some(Selection::Commit(id)) = selection
            && loaded.as_ref() != Some(&id)
        {
            self.load_details(controller, id);
        }
    }
}
