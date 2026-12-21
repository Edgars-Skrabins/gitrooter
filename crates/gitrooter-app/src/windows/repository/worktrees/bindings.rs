use std::rc::Rc;

use slint::ComponentHandle;

use crate::WorktreesViewState;
use crate::windows::WindowController;
use crate::windows::repository::worktrees::diff_mode::DiffMode;
use crate::windows::repository::worktrees::rows::SortOrder;
use crate::windows::repository::worktrees::{DEFAULT_PATH_CHARS, LIST_SPLITTER, WorktreesState};
use crate::windows::system_open::{open_folder, open_terminal};

impl WorktreesState {
    pub(super) fn bind(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let ui = controller.component().global::<WorktreesViewState>();
        let weak = self.this.clone();
        let with = move |action: &dyn Fn(&WorktreesState)| {
            if let Some(state) = weak.upgrade() {
                action(&state);
            }
        };
        let handler = Rc::new(with);

        let on = Rc::clone(&handler);
        ui.on_row_clicked(move |id| on(&|state| state.select(&id)));
        let on = Rc::clone(&handler);
        ui.on_filter_edited(move |text| {
            on(&|state| {
                *state.filter.borrow_mut() = text.to_string();
                state.refresh_rows();
            });
        });
        let on = Rc::clone(&handler);
        ui.on_sort_selected(move |index| {
            on(&|state| {
                state.sort.set(SortOrder::from_index(index));
                state.refresh_rows();
                state.reveal_selected();
            });
        });
        let on = Rc::clone(&handler);
        ui.on_path_chars_changed(move |chars| {
            on(&|state| {
                let chars = usize::try_from(chars).unwrap_or(DEFAULT_PATH_CHARS);
                if state.path_chars.replace(chars) != chars {
                    state.refresh_rows();
                }
            });
        });
        let on = Rc::clone(&handler);
        ui.on_list_resized(move |width| {
            on(&|state| {
                if let Some(controller) = state.controller.upgrade() {
                    controller.update_window_state(|window| {
                        window
                            .splitter_positions
                            .insert(LIST_SPLITTER.to_owned(), width);
                    });
                }
            });
        });
        let on = Rc::clone(&handler);
        ui.on_locate(move |id| on(&|state| state.locate(&id)));
        let on = Rc::clone(&handler);
        ui.on_prune(move |id| on(&|state| state.prune_one(&id)));
        let on = Rc::clone(&handler);
        ui.on_prune_stale(move || on(&|state| state.prune_stale()));
        let on = Rc::clone(&handler);
        ui.on_open_folder(move || {
            on(&|state| state.open_selected(open_folder, "Could not open the folder"));
        });
        let on = Rc::clone(&handler);
        ui.on_open_terminal(move || {
            on(&|state| state.open_selected(open_terminal, "Could not open a terminal"));
        });
        let on = Rc::clone(&handler);
        ui.on_pull_request_shown(move |number| {
            on(&|state| {
                if let (Some(controller), Ok(number)) =
                    (state.controller.upgrade(), u64::try_from(number))
                {
                    controller.show_pull_request(number);
                }
            });
        });
        let on = Rc::clone(&handler);
        ui.on_open_window(move || on(&|state| state.open_window()));
        let on = Rc::clone(&handler);
        ui.on_path_copied(move || {
            on(&|state| {
                if let Some(controller) = state.controller.upgrade() {
                    controller.toasts().info("Path copied", "");
                }
            });
        });
        let on = Rc::clone(&handler);
        ui.on_diff_mode_selected(move |mode| {
            on(&|state| state.set_mode(DiffMode::from_index(mode)))
        });
        let on = Rc::clone(&handler);
        ui.on_base_selected(move |branch| on(&|state| state.set_base(&branch)));
        let on = Rc::clone(&handler);
        ui.on_branch_filter_edited(move |text| {
            on(&|state| {
                *state.branch_filter.borrow_mut() = text.to_string();
                state.refresh_branch_choices();
            });
        });
    }
}
