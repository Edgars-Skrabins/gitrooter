use slint::{ComponentHandle, SharedString};

use crate::model_index::index;
use crate::windows::repository::handlers::{handler0, handler1, handler2};
use crate::windows::repository::pull_requests::{
    COMMITS_ABOVE_SPLITTER, COMMITS_SPLITTER, LIST_SPLITTER, PullRequestsView,
};
use crate::{PullRequestScope, PullRequestTab, PullRequestsViewState};

impl PullRequestsView {
    pub(super) fn bind(&self) {
        let ui = self.workspace.window.global::<PullRequestsViewState>();
        self.bind_list(&ui);
        self.bind_details(&ui);
        self.bind_sizes(&ui);
    }

    fn bind_list(&self, ui: &PullRequestsViewState) {
        let this = &self.this;
        ui.on_refresh(handler0(this, PullRequestsView::refresh));
        ui.on_open_launcher(handler0(this, |view| view.workspace.show_launcher()));
        ui.on_repository_selected(handler1(this, |view, row: i32| {
            view.choose_repository(index(row));
        }));
        ui.on_scope_selected(handler1(this, |view, scope: PullRequestScope| {
            view.select_scope(scope);
        }));
        ui.on_filter_edited(handler1(this, |view, text: SharedString| {
            view.set_filter(&text);
        }));
        ui.on_more_requested(handler0(this, PullRequestsView::show_more));
        ui.on_selected(handler1(this, |view, number: i32| {
            if let Ok(number) = u64::try_from(number) {
                view.select(number);
            }
        }));
        ui.on_moved(handler1(this, |view, rows: i32| view.move_selection(rows)));
        ui.on_compare_all_requested(handler0(this, PullRequestsView::compare_with_all));
    }

    fn bind_details(&self, ui: &PullRequestsViewState) {
        let this = &self.this;
        ui.on_tab_selected(handler1(this, |view, tab: PullRequestTab| {
            view.select_tab(tab);
        }));
        ui.on_commit_selected(handler1(this, |view, row: i32| {
            view.select_commit(index(row));
        }));
        ui.on_all_checks_requested(handler0(this, PullRequestsView::show_all_checks));
        ui.on_link_opened(handler1(this, |view, address: SharedString| {
            view.open_link(&address);
        }));
        ui.on_address_copied(handler0(this, |view| {
            view.workspace.toasts.info("Link copied", "");
        }));
        ui.on_worktree_shown(handler0(this, PullRequestsView::show_worktree));
    }

    fn bind_sizes(&self, ui: &PullRequestsViewState) {
        ui.on_list_resized(handler1(&self.this, |view, width: f32| {
            view.workspace.save_splitter(LIST_SPLITTER, width);
        }));
        ui.on_commits_resized(handler2(&self.this, |view, size: f32, stacked: bool| {
            let splitter = if stacked {
                COMMITS_ABOVE_SPLITTER
            } else {
                COMMITS_SPLITTER
            };
            view.workspace.save_splitter(splitter, size);
        }));
    }
}
