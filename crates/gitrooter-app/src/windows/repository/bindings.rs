use std::rc::Rc;

use crate::windows::repository::RepositoryController;

impl RepositoryController {
    pub(super) fn bind(self: &Rc<Self>) {
        self.bind_branches();
        self.bind_sync();
        let window = &self.workspace.window;
        window.on_fetch(self.handler(|controller| controller.open_fetch()));
        window.on_pull(self.handler(|controller| controller.open_pull()));
        window.on_push(self.handler(|controller| controller.open_push(None)));
        window
            .on_create_branch_requested(self.handler(|controller| controller.open_create_branch()));
        window.on_stash_requested(self.handler(|controller| controller.stashes.open_stash()));
        window.on_open_terminal(self.handler(|controller| controller.workspace.open_terminal()));
        window.on_open_folder(self.handler(|controller| controller.workspace.open_folder()));
        window.on_cancel_task(self.handler(|controller| controller.workspace.cancel_task()));
        window.on_continue_operation(self.handler(|controller| controller.continue_operation()));
        window.on_skip_commit(self.handler(|controller| controller.skip_commit()));
        window.on_abort_operation(self.handler(|controller| controller.abort_operation()));
        window.on_confirm_accepted(
            self.handler(|controller| controller.workspace.confirm_accepted()),
        );
        window.on_dialog_cancelled(
            self.handler(|controller| controller.workspace.dialog_cancelled()),
        );

        let weak = Rc::downgrade(self);
        window.on_menu_activated(move |id| {
            if let Some(controller) = weak.upgrade() {
                controller.menu_activated(&id);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_tab_selected(move |tab| {
            if let Some(controller) = weak.upgrade() {
                controller.select_tab(tab);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_sidebar_filter_edited(move |text| {
            if let Some(controller) = weak.upgrade() {
                controller.filter_sidebar(&text);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_sidebar_row_clicked(move |row| {
            if let Some(controller) = weak.upgrade() {
                controller.sidebar_row_clicked(&row.id);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_sidebar_row_double_clicked(move |row| {
            if let Some(controller) = weak.upgrade() {
                controller.sidebar_row_double_clicked(&row.id);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_sidebar_row_toggled(move |row| {
            if let Some(controller) = weak.upgrade() {
                controller.toggle_sidebar_row(&row.id);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_sidebar_row_context_requested(move |row, _, _| {
            if let Some(controller) = weak.upgrade() {
                controller.sidebar_context_requested(&row.id);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_sidebar_add_requested(move |row| {
            if let Some(controller) = weak.upgrade() {
                controller.sidebar_add_requested(&row.id);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_sidebar_menu_activated(move |id| {
            weak.upgrade()
                .map(|controller| controller.sidebar_menu_activated(&id))
                .unwrap_or_default()
                .into()
        });
        let weak = Rc::downgrade(self);
        window.on_sidebar_resized(move |width| {
            if let Some(controller) = weak.upgrade() {
                controller
                    .workspace
                    .update_window_state(|state| state.sidebar_width = Some(width));
            }
        });
        let weak = Rc::downgrade(self);
        window.on_toast_dismissed(move |id| {
            if let Some(controller) = weak.upgrade() {
                controller.workspace.toasts.dismiss(id);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_toast_action(move |id| {
            if let Some(controller) = weak.upgrade() {
                controller.toast_action(id, 0);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_toast_alternative(move |id| {
            if let Some(controller) = weak.upgrade() {
                controller.toast_action(id, 1);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_stash(move |message, include_untracked, keep_index| {
            if let Some(controller) = weak.upgrade() {
                controller
                    .stashes
                    .stash(message.trim().to_owned(), include_untracked, keep_index);
            }
        });
        self.bind_tags();
        self.bind_remotes();
        self.bind_identity();
    }

    pub(super) fn handler(
        self: &Rc<Self>,
        action: impl Fn(&Rc<Self>) + 'static,
    ) -> impl FnMut() + 'static {
        let weak = Rc::downgrade(self);
        move || {
            if let Some(controller) = weak.upgrade() {
                action(&controller);
            }
        }
    }
}
