use slint::{ComponentHandle, SharedString};

use crate::model_index::index;
use crate::windows::repository::files::{FilesView, LIST_SPLITTER};
use crate::windows::repository::handlers::{handler0, handler1, handler2};
use crate::{FileViewMode, FileViewState};

impl FilesView {
    pub(super) fn bind(&self) {
        let ui = self.workspace.window.global::<FileViewState>();
        let this = &self.this;
        ui.on_back(handler0(this, |view| {
            if !view.go_back() {
                view.close();
            }
        }));
        ui.on_open_file(handler0(this, |view| view.open_externally()));
        ui.on_mode_selected(handler1(this, |view, mode: FileViewMode| {
            view.select_mode(mode);
        }));
        ui.on_commit_selected(handler1(this, |view, row: i32| {
            view.select_commit(index(row));
        }));
        ui.on_more_requested(handler0(this, |view| view.load_more()));
        ui.on_list_resized(handler1(this, |view, width: f32| {
            view.workspace.save_splitter(LIST_SPLITTER, width);
        }));
        ui.on_line_clicked(handler1(this, |view, row: i32| {
            view.show_line_commit(index(row));
        }));
        ui.on_line_action(handler2(this, |view, row: i32, id: SharedString| {
            view.line_action(index(row), &id).unwrap_or_default().into()
        }));
    }
}
