use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::Diff;
use slint::SharedString;

use crate::Tone;
use crate::windows::repository::RepositoryController;
use crate::windows::repository::changes::diff_load::DiffLoad;
use crate::windows::repository::changes::file_list::{ChangeArea, ChangeStatus};
use crate::windows::repository::changes::file_menu::file_actions;
use crate::windows::repository::changes::rows::view_status;
use crate::windows::repository::changes::staging::actions;
use crate::windows::repository::changes::{ChangesView, Selected, Shown, global};

impl ChangesView {
    pub(super) fn show_empty(&self, controller: &Rc<RepositoryController>) {
        let ui = global(controller);
        let state = self.state.borrow();
        ui.set_has_file(false);
        if !state.loaded {
            ui.set_empty_title("Loading changes…".into());
            ui.set_empty_message(SharedString::new());
        } else if state.lists.total() == 0 {
            ui.set_empty_title("No local changes".into());
            ui.set_empty_message(
                "Edits, new files and deletions in this worktree appear here as you make them."
                    .into(),
            );
        } else {
            ui.set_empty_title("No file selected".into());
            ui.set_empty_message("Select a file to see its changes.".into());
        }
    }

    pub(super) fn load_diff(&self, controller: &Rc<RepositoryController>, keep: bool) {
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let Some((area, file)) = self.selected_file() else {
            self.diff.clear();
            self.state.borrow_mut().shown = None;
            self.show_empty(controller);
            return;
        };
        let ui = global(controller);
        let mode = if area == ChangeArea::Unstaged && file.status == ChangeStatus::Untracked {
            ("Untracked", Tone::Info)
        } else {
            match area {
                ChangeArea::Conflicted => ("Conflicted", Tone::Danger),
                ChangeArea::Unstaged => ("Unstaged", Tone::Warning),
                ChangeArea::Staged => ("Staged", Tone::Success),
            }
        };
        ui.set_has_file(true);
        ui.set_file_name(file.name().into());
        ui.set_file_directory(file.directory().into());
        ui.set_file_status(view_status(file.status));
        ui.set_file_mode(mode.0.into());
        ui.set_file_mode_tone(mode.1);
        ui.set_file_actions(actions(&file_actions(area)));
        let same =
            self.state.borrow().shown.as_ref().is_some_and(|shown| {
                shown.selected.area == area && shown.selected.path == file.path
            });
        if !same {
            self.diff.clear();
            self.state.borrow_mut().shown = None;
            self.diff.set_loading(true);
            self.diff.scroll_to(0.0, 0.0);
            self.refresh_patch_actions(controller);
        }
        let request = DiffLoad {
            area,
            file,
            context_lines: self.diff.context_lines(),
            ignore_whitespace: self.diff.ignore_whitespace(),
        };
        let repository = Arc::clone(controller.repository());
        let weak = Rc::downgrade(controller);
        controller.spawn(
            move || {
                let result = request.load(&repository);
                (request, result)
            },
            move |(request, result)| {
                if let Some(controller) = weak.upgrade() {
                    controller
                        .changes
                        .diff_loaded(&controller, generation, request, result, keep);
                }
            },
        );
    }

    fn diff_loaded(
        &self,
        controller: &Rc<RepositoryController>,
        generation: u64,
        load: DiffLoad,
        result: gitrooter_git::Result<Diff>,
        keep: bool,
    ) {
        if generation != self.generation.get() {
            return;
        }
        let selected = Selected {
            area: load.area,
            path: load.file.path.clone(),
        };
        self.diff.set_loading(false);
        let diff = match result {
            Ok(diff) => diff,
            Err(error) => {
                self.diff.clear();
                self.state.borrow_mut().shown = None;
                self.diff
                    .set_empty("Could not load the diff", &error.to_string());
                self.refresh_patch_actions(controller);
                return;
            }
        };
        let (unchanged, same_file) = {
            let state = self.state.borrow();
            let same_file = state
                .shown
                .as_ref()
                .is_some_and(|shown| shown.selected == selected);
            let unchanged = same_file
                && state
                    .shown
                    .as_ref()
                    .is_some_and(|shown| *shown.diff == diff);
            (unchanged, same_file)
        };
        if unchanged {
            if let Some(shown) = self.state.borrow_mut().shown.as_mut() {
                shown.load = load;
            }
            return;
        }
        let scroll = (keep && same_file).then(|| self.diff.scroll());
        let diff = Arc::new(diff);
        self.diff.show(Arc::clone(&diff));
        let empty = diff.files.is_empty();
        self.state.borrow_mut().shown = Some(Shown {
            selected,
            load,
            diff,
        });
        if empty {
            self.diff.set_empty(
                "No content changes",
                "The file is empty or only its mode or line endings changed.",
            );
        }
        if let Some((x, y)) = scroll {
            self.diff.scroll_to(x, y);
        }
        self.refresh_patch_actions(controller);
    }
}
