use slint::SharedString;

use crate::model_index::index;
use crate::windows::repository::handlers::{handler0, handler1, handler2};
use crate::windows::repository::history::{DETAILS_RIGHT, HistoryView, SPLITTER_PREFIX};
use crate::{HistoryViewState, WorkspaceTab};

impl HistoryView {
    pub(super) fn bind(&self) {
        let ui = self.ui();
        self.bind_filter(&ui);
        self.bind_list(&ui);
        self.bind_menus(&ui);
        self.bind_details(&ui);
    }

    fn bind_filter(&self, ui: &HistoryViewState) {
        let this = &self.this;
        ui.on_scope_selected(handler1(this, |view, name: SharedString| {
            view.scope_selected(&name);
        }));
        ui.on_scope_filter_edited(handler1(this, |view, _: SharedString| {
            view.show_scope_matches();
        }));
        ui.on_search_edited(handler1(this, |view, _: SharedString| view.search_edited()));
        ui.on_remotes_toggled(handler1(this, |view, show: bool| {
            view.remotes_toggled(show);
        }));
    }

    fn bind_list(&self, ui: &HistoryViewState) {
        let this = &self.this;
        ui.on_row_selected(handler1(this, |view, index: i32| view.select_row(index)));
        ui.on_rows_shown(handler2(this, |view, first: i32, count: i32| {
            view.rows_shown(index(first) + index(count));
        }));
        ui.on_ref_clicked(handler2(this, |view, row: i32, label: i32| {
            view.ref_clicked(row, label);
        }));
        ui.on_uncommitted_opened(handler0(this, |view| {
            view.workspace.select_tab(WorkspaceTab::Changes);
        }));
    }

    fn bind_menus(&self, ui: &HistoryViewState) {
        let this = &self.this;
        ui.on_commit_context_requested(handler1(this, |view, index: i32| {
            view.commit_context(index);
        }));
        ui.on_commit_action(handler1(this, |view, id: SharedString| {
            view.commit_action(&id);
        }));
        ui.on_ref_context_requested(handler2(this, |view, row: i32, label: i32| {
            view.ref_context(row, label);
        }));
        ui.on_ref_action(handler1(this, |view, id: SharedString| {
            view.ref_action(&id)
        }));
    }

    fn bind_details(&self, ui: &HistoryViewState) {
        let this = &self.this;
        ui.on_parent_clicked(handler1(this, |view, id: SharedString| {
            view.parent_clicked(&id);
        }));
        ui.on_file_selected(handler1(this, |view, index: i32| view.select_file(index)));
        ui.on_details_toggled(handler1(this, |view, visible: bool| {
            view.details_toggled(visible);
        }));
        ui.on_details_moved(handler1(this, |view, right: bool| {
            view.workspace.save_view_choice(DETAILS_RIGHT, right);
        }));
        ui.on_pane_resized(handler2(this, |view, key: SharedString, size: f32| {
            view.workspace
                .save_splitter(&format!("{SPLITTER_PREFIX}{key}"), size);
        }));
    }
}
