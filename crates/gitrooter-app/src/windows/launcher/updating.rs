use std::rc::Weak;

use super::LauncherController;
use crate::windows::system_open::open_address;
use crate::{AppContext, LauncherUpdate, Tone};

impl LauncherController {
    pub(super) fn wire_updates(&self, context: Weak<AppContext>) {
        let window = &self.window;
        let check_context = context.clone();
        window.on_check_for_updates(move || {
            if let Some(context) = check_context.upgrade() {
                context.check_for_updates();
            }
        });
        let install_context = context.clone();
        window.on_install_update(move || {
            if let Some(context) = install_context.upgrade() {
                context.install_update();
            }
        });
        let cancel_context = context.clone();
        window.on_cancel_update(move || {
            if let Some(context) = cancel_context.upgrade() {
                context.cancel_update();
            }
        });
        let handle = self.handle.clone();
        window.on_show_update_page(move || {
            let Some(page) = context.upgrade().and_then(|context| context.update_page()) else {
                return;
            };
            if let Err(error) = open_address(&page) {
                handle.notify(
                    Tone::Danger,
                    "Could not open the browser",
                    &error.to_string(),
                );
            }
        });
    }

    pub fn show_update(&self, update: LauncherUpdate) {
        self.window.set_update(update);
    }

    pub fn open_update(&self) {
        self.window.set_update_open(true);
    }

    pub fn is_busy(&self) -> bool {
        self.window.get_clone_running() || self.window.get_sign_in_busy()
    }
}
