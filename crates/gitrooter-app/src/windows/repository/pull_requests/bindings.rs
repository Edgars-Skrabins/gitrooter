use std::rc::Rc;

use slint::ComponentHandle;

use crate::PullRequestsViewState;
use crate::model_index::index;
use crate::windows::repository::RepositoryController;
use crate::windows::repository::pull_requests::{
    COMMITS_ABOVE_SPLITTER, COMMITS_SPLITTER, LIST_SPLITTER, PullRequestsView,
};

impl PullRequestsView {
    pub(super) fn bind(&self, controller: &Rc<RepositoryController>) {
        let ui = controller
            .workspace
            .window
            .global::<PullRequestsViewState>();
        let weak = Rc::downgrade(controller);
        let with = move |action: &dyn Fn(&Rc<RepositoryController>)| {
            if let Some(controller) = weak.upgrade() {
                action(&controller);
            }
        };
        let on = with.clone();
        ui.on_refresh(move || on(&|controller| controller.pull_requests.refresh()));
        let on = with.clone();
        ui.on_open_launcher(move || on(&|controller| controller.workspace.show_launcher()));
        let on = with.clone();
        ui.on_repository_selected(move |row| {
            on(&|controller| controller.pull_requests.choose_repository(index(row)));
        });
        let on = with.clone();
        ui.on_scope_selected(move |scope| {
            on(&|controller| controller.pull_requests.select_scope(scope));
        });
        let on = with.clone();
        ui.on_filter_edited(move |text| {
            on(&|controller| controller.pull_requests.set_filter(&text));
        });
        let on = with.clone();
        ui.on_more_requested(move || on(&|controller| controller.pull_requests.show_more()));
        let on = with.clone();
        ui.on_selected(move |number| {
            on(&|controller| {
                if let Ok(number) = u64::try_from(number) {
                    controller.pull_requests.select(number);
                }
            });
        });
        let on = with.clone();
        ui.on_moved(move |rows| {
            on(&|controller| controller.pull_requests.move_selection(rows));
        });
        let on = with.clone();
        ui.on_list_resized(move |width| {
            on(&|controller| save_size(controller, LIST_SPLITTER, width));
        });
        let on = with.clone();
        ui.on_commits_resized(move |size, stacked| {
            let splitter = if stacked {
                COMMITS_ABOVE_SPLITTER
            } else {
                COMMITS_SPLITTER
            };
            on(&|controller| save_size(controller, splitter, size));
        });
        let on = with.clone();
        ui.on_tab_selected(move |tab| {
            on(&|controller| controller.pull_requests.select_tab(tab));
        });
        let on = with.clone();
        ui.on_commit_selected(move |row| {
            on(&|controller| controller.pull_requests.select_commit(index(row)));
        });
        let on = with.clone();
        ui.on_all_checks_requested(move || {
            on(&|controller| controller.pull_requests.show_all_checks());
        });
        let on = with.clone();
        ui.on_compare_all_requested(move || {
            on(&|controller| controller.pull_requests.compare_with_all());
        });
        let on = with.clone();
        ui.on_link_opened(move |address| {
            on(&|controller| controller.pull_requests.open_link(&address));
        });
        let on = with.clone();
        ui.on_address_copied(move || {
            on(&|controller| {
                controller.workspace.toasts.info("Link copied", "");
            });
        });
        ui.on_worktree_shown(move || {
            with(&|controller| controller.pull_requests.show_worktree());
        });
    }
}

fn save_size(controller: &RepositoryController, splitter: &str, size: f32) {
    controller.workspace.update_window_state(|state| {
        state.splitter_positions.insert(splitter.to_owned(), size);
    });
}
