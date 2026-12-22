use std::rc::Weak;

use slint::SharedString;

use super::launcher_handle::with_window;
use super::{LauncherController, NEW_TOKEN_PAGE};
use crate::Tone;
use crate::app_context::AppContext;
use crate::github_address::Protocol;
use crate::windows::system_open::open_address;

impl LauncherController {
    pub(super) fn wire_github(&self, context: Weak<AppContext>) {
        let window = &self.window;
        let handle = self.handle.clone();
        window.on_remote_query_changed(with_window(
            &handle,
            |handle, window, query: SharedString| {
                handle.set_remote_query(window, &query);
            },
        ));
        let handle = self.handle.clone();
        window.on_refresh_remote(move || {
            if let Some(window) = handle.window.upgrade() {
                handle.load_remote(&window);
            }
        });
        let handle = self.handle.clone();
        window.on_clone_remote(move |index| {
            let (Some(window), Some(context)) = (handle.window.upgrade(), context.upgrade()) else {
                return;
            };
            let url = usize::try_from(index).ok().and_then(|index| {
                handle
                    .state()
                    .remote
                    .get(index)
                    .map(|repository| repository.https_url.clone())
            });
            if let Some(url) = url {
                let settings = context.settings();
                let protocol = if settings.clone_with_ssh {
                    Protocol::Ssh
                } else {
                    Protocol::Https
                };
                handle.show_clone(&window, &url, &settings.clone_root);
                handle.set_clone_protocol(&window, protocol);
            }
        });
        let handle = self.handle.clone();
        window.on_show_sign_in(move || {
            if let Some(window) = handle.window.upgrade() {
                handle.show_sign_in(&window);
            }
        });
        let handle = self.handle.clone();
        window.on_sign_in(with_window(
            &handle,
            |handle, window, token: SharedString| {
                handle.sign_in(window, &token);
            },
        ));
        let handle = self.handle.clone();
        window.on_cancel_sign_in(move || {
            if let Some(window) = handle.window.upgrade() {
                handle.cancel_sign_in(&window);
            }
        });
        let handle = self.handle.clone();
        window.on_create_token(move || {
            if let Err(error) = open_address(NEW_TOKEN_PAGE) {
                handle.notify(
                    Tone::Danger,
                    "Could not open the browser",
                    &error.to_string(),
                );
            }
        });
        let handle = self.handle.clone();
        window.on_sign_out(move || handle.sign_out());
    }
}
