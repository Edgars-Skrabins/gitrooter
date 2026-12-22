use std::rc::{Rc, Weak};

use crate::WorkspaceTab;
use crate::model_index::index;
use crate::windows::repository::RepositoryController;
use crate::windows::repository::history::{
    DETAILS_RIGHT, HistoryView, SPLITTER_PREFIX, state_of, with_view,
};

impl HistoryView {
    pub(super) fn bind(&self, controller: &Rc<RepositoryController>) {
        let ui = state_of(controller);
        let weak = &self.controller;
        ui.on_scope_selected(handler(
            weak,
            |view, controller, name: slint::SharedString| {
                view.scope_selected(controller, &name);
            },
        ));
        ui.on_scope_filter_edited(handler(
            weak,
            |view, controller, _text: slint::SharedString| {
                view.show_scope_matches(controller);
            },
        ));
        ui.on_search_edited(handler(
            weak,
            |view, controller, _text: slint::SharedString| {
                view.search_edited(controller);
            },
        ));
        ui.on_remotes_toggled(handler(weak, |view, controller, show: bool| {
            view.remotes_toggled(controller, show);
        }));
        ui.on_row_selected(handler(weak, |view, controller, index: i32| {
            view.select_row(controller, index);
        }));
        let opened = self.controller.clone();
        ui.on_uncommitted_opened(move || {
            with_view(&opened, |_, controller| {
                controller.select_tab(WorkspaceTab::Changes);
            });
        });
        ui.on_parent_clicked(handler(
            weak,
            |view, controller, id: slint::SharedString| {
                view.parent_clicked(controller, &id);
            },
        ));
        ui.on_file_selected(handler(weak, |view, controller, index: i32| {
            view.select_file(controller, index);
        }));
        ui.on_commit_context_requested(handler(weak, |view, controller, index: i32| {
            view.commit_context(controller, index);
        }));
        ui.on_commit_action(handler(
            weak,
            |view, controller, id: slint::SharedString| {
                view.commit_action(controller, &id);
            },
        ));
        ui.on_ref_action(handler(
            weak,
            |view, controller, id: slint::SharedString| {
                view.ref_action(controller, &id);
            },
        ));
        ui.on_details_toggled(handler(weak, |view, controller, visible: bool| {
            view.details_toggled(controller, visible);
        }));
        ui.on_details_moved(handler(weak, |_, controller, right: bool| {
            controller.workspace.save_view_choice(DETAILS_RIGHT, right);
        }));
        let weak = self.controller.clone();
        ui.on_rows_shown(move |first, count| {
            with_view(&weak, |view, controller| {
                view.rows_shown(controller, index(first) + index(count));
            });
        });
        let weak = self.controller.clone();
        ui.on_ref_context_requested(move |row, label| {
            with_view(&weak, |view, controller| {
                view.ref_context(controller, row, label);
            });
        });
        let weak = self.controller.clone();
        ui.on_ref_clicked(move |row, label| {
            with_view(&weak, |view, controller| {
                view.ref_clicked(controller, row, label);
            });
        });
        let weak = self.controller.clone();
        ui.on_pane_resized(move |key, size| {
            if let Some(controller) = weak.upgrade() {
                controller.workspace.update_window_state(|state| {
                    state
                        .splitter_positions
                        .insert(format!("{SPLITTER_PREFIX}{key}"), size);
                });
            }
        });
    }
}

fn handler<A>(
    weak: &Weak<RepositoryController>,
    action: impl Fn(&HistoryView, &Rc<RepositoryController>, A) + 'static,
) -> impl FnMut(A) + 'static {
    let weak = weak.clone();
    move |argument| {
        if let Some(controller) = weak.upgrade() {
            action(&controller.history, &controller, argument);
        }
    }
}
