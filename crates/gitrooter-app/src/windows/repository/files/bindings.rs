use std::rc::Rc;

use slint::ComponentHandle;

use crate::FileViewState;
use crate::model_index::index;
use crate::windows::WindowController;
use crate::windows::repository::RepositoryController;
use crate::windows::repository::files::{FilesView, LIST_SPLITTER};

impl FilesView {
    pub(super) fn bind(&self, controller: &Rc<RepositoryController>) {
        let ui = controller.component().global::<FileViewState>();
        let weak = Rc::downgrade(controller);
        let with = move |action: &dyn Fn(&Rc<RepositoryController>)| {
            if let Some(controller) = weak.upgrade() {
                action(&controller);
            }
        };
        let on = with.clone();
        ui.on_back(move || {
            on(&|controller| {
                if !controller.files.go_back() {
                    controller.close_file();
                }
            });
        });
        let on = with.clone();
        ui.on_open_file(move || on(&|controller| controller.files.open_externally()));
        let on = with.clone();
        ui.on_mode_selected(move |mode| on(&|controller| controller.files.select_mode(mode)));
        let on = with.clone();
        ui.on_commit_selected(move |row| {
            on(&|controller| controller.files.select_commit(index(row)));
        });
        let on = with.clone();
        ui.on_more_requested(move || on(&|controller| controller.files.load_more()));
        let on = with.clone();
        ui.on_list_resized(move |width| {
            on(&|controller| {
                controller.update_window_state(|state| {
                    state
                        .splitter_positions
                        .insert(LIST_SPLITTER.to_owned(), width);
                });
            });
        });
        ui.on_line_clicked(move |row| {
            with(&|controller| controller.files.show_line_commit(index(row)));
        });
        let weak = Rc::downgrade(controller);
        ui.on_line_action(move |row, id| {
            weak.upgrade()
                .and_then(|controller| {
                    controller
                        .files
                        .line_action(&controller, index(row), id.as_str())
                })
                .unwrap_or_default()
                .into()
        });
    }
}
