use std::rc::{Rc, Weak};

use slint::SharedString;

use crate::windows::repository::RepositoryController;
use crate::windows::repository::handlers::{handler0, handler1, handler3};
use crate::{RepositoryWindow, SidebarRow, WorkspaceTab};

impl RepositoryController {
    pub(super) fn bind(self: &Rc<Self>) {
        let window = &self.workspace.window;
        let this = Rc::downgrade(self);
        bind_toolbar(window, &this);
        bind_operation(window, &this);
        bind_sidebar(window, &this);
        bind_toasts(window, &this);
        self.bind_branches();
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
    window.on_create_branch_requested(handler0(this, |controller| {
        controller.open_create_branch();
    }));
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

fn bind_sidebar(window: &RepositoryWindow, this: &Weak<RepositoryController>) {
    window.on_sidebar_filter_edited(handler1(this, |controller, text: SharedString| {
        controller.filter_sidebar(&text);
    }));
    window.on_sidebar_row_clicked(handler1(this, |controller, row: SidebarRow| {
        controller.sidebar_row_clicked(&row.id);
    }));
    window.on_sidebar_row_double_clicked(handler1(this, |controller, row: SidebarRow| {
        controller.sidebar_row_double_clicked(&row.id);
    }));
    window.on_sidebar_row_toggled(handler1(this, |controller, row: SidebarRow| {
        controller.toggle_sidebar_row(&row.id);
    }));
    window.on_sidebar_row_context_requested(handler3(
        this,
        |controller, row: SidebarRow, _: f32, _: f32| {
            controller.sidebar_context_requested(&row.id);
        },
    ));
    window.on_sidebar_add_requested(handler1(this, |controller, row: SidebarRow| {
        controller.sidebar_add_requested(&row.id);
    }));
    window.on_sidebar_menu_activated(handler1(this, |controller, id: SharedString| {
        controller.sidebar_menu_activated(&id).into()
    }));
    window.on_sidebar_resized(handler1(this, |controller, width: f32| {
        controller
            .workspace
            .update_window_state(|state| state.sidebar_width = Some(width));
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
