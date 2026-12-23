use std::rc::{Rc, Weak};

use slint::{ComponentHandle, Model, SharedString};

use crate::model_index::count;
use crate::windows::repository::RepositoryController;
use crate::windows::repository::handlers::{handler0, handler1, handler3};
use crate::{BranchesViewState, RefMenuState, RepositoryWindow, WorkspaceTab};

impl RepositoryController {
    pub(super) fn bind(self: &Rc<Self>) {
        let window = &self.workspace.window;
        let this = Rc::downgrade(self);
        bind_toolbar(window, &this);
        bind_operation(window, &this);
        bind_refs(window, &this);
        bind_toasts(window, &this);
        self.bind_branches();
        self.bind_branch_switcher();
        self.bind_preferences();
        self.bind_tabs();
        self.bind_sync();
        self.bind_tags();
        self.bind_remotes();
        self.bind_identity();
    }
}

fn bind_toolbar(window: &RepositoryWindow, this: &Weak<RepositoryController>) {
    window.on_fetch(handler0(this, |controller| controller.open_fetch()));
    window.on_pull(handler0(this, |controller| controller.open_pull()));
    window.on_push(handler0(this, |controller| controller.open_push(None)));
    window.on_refresh_requested(handler0(this, |controller| controller.reload_all()));
    window.on_stash_requested(handler0(this, |controller| controller.stashes.open_stash()));
    window.on_stash(handler3(
        this,
        |controller, message: SharedString, include_untracked: bool, keep_index: bool| {
            controller
                .stashes
                .stash(message.trim().to_owned(), include_untracked, keep_index);
        },
    ));
    window.on_open_terminal(handler0(this, |controller| {
        controller.workspace.open_terminal();
    }));
    window.on_open_folder(handler0(this, |controller| {
        controller.workspace.open_folder();
    }));
    window.on_menu_activated(handler1(this, |controller, id: SharedString| {
        controller.menu_activated(&id);
    }));
    window.on_tab_selected(handler1(this, |controller, tab: WorkspaceTab| {
        controller.select_tab(tab);
    }));
}

fn bind_operation(window: &RepositoryWindow, this: &Weak<RepositoryController>) {
    window.on_cancel_task(handler0(this, |controller| {
        controller.workspace.cancel_task();
    }));
    window.on_continue_operation(handler0(this, |controller| {
        controller.continue_operation();
    }));
    window.on_skip_commit(handler0(this, |controller| controller.skip_commit()));
    window.on_abort_operation(handler0(this, |controller| controller.abort_operation()));
    window.on_confirm_accepted(handler0(this, |controller| {
        controller.workspace.confirm_accepted();
    }));
    window.on_dialog_cancelled(handler0(this, |controller| {
        controller.workspace.dialog_cancelled();
    }));
}

fn bind_refs(window: &RepositoryWindow, this: &Weak<RepositoryController>) {
    let menu = window.global::<RefMenuState>();
    menu.on_requested(handler1(this, |controller, id: SharedString| {
        controller.ref_context_requested(&id);
    }));
    menu.on_activated(handler1(this, |controller, action: SharedString| {
        SharedString::from(controller.ref_menu_activated(&action))
    }));
    let ui = window.global::<BranchesViewState>();
    ui.on_filter_edited(handler1(this, |controller, text: SharedString| {
        controller.filter_refs(&text);
    }));
    let window = window.as_weak();
    ui.on_row_of(move |id| {
        window
            .upgrade()
            .and_then(|window| {
                let rows = window.global::<BranchesViewState>().get_rows();
                rows.iter().position(|row| row.id == id)
            })
            .map_or(-1, count)
    });
    ui.on_row_clicked(handler1(this, |controller, id: SharedString| {
        controller.branches.show(&id);
    }));
    ui.on_row_activated(handler1(this, |controller, id: SharedString| {
        controller.ref_row_activated(&id);
    }));
    ui.on_row_toggled(handler1(this, |controller, id: SharedString| {
        controller.toggle_ref_row(&id);
    }));
    ui.on_add_requested(handler1(this, |controller, id: SharedString| {
        controller.ref_add_requested(&id);
    }));
    ui.on_folder_requested(handler0(this, |controller| {
        controller.open_create_folder("")
    }));
    ui.on_action(handler1(this, |controller, action: SharedString| {
        controller.selected_ref_action(&action);
    }));
}

fn bind_toasts(window: &RepositoryWindow, this: &Weak<RepositoryController>) {
    window.on_toast_dismissed(handler1(this, |controller, id: i32| {
        controller.workspace.toasts.dismiss(id);
    }));
    window.on_toast_action(handler1(this, |controller, id: i32| {
        controller.toast_action(id, 0);
    }));
    window.on_toast_alternative(handler1(this, |controller, id: i32| {
        controller.toast_action(id, 1);
    }));
}
