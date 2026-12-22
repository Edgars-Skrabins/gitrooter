use std::path::PathBuf;
use std::rc::Weak;

use slint::SharedString;

use super::LauncherController;
use super::file_picker::pick_folder;
use super::launcher_handle::with_window;
use crate::app_context::AppContext;
use crate::github_address::Protocol;

impl LauncherController {
    pub(super) fn wire_cloning(&self, context: Weak<AppContext>) {
        let window = &self.window;
        let handle = self.handle.clone();
        let protocol_context = context.clone();
        window.on_clone_protocol_selected(move |ssh| {
            let (Some(window), Some(context)) =
                (handle.window.upgrade(), protocol_context.upgrade())
            else {
                return;
            };
            let protocol = if ssh { Protocol::Ssh } else { Protocol::Https };
            handle.set_clone_protocol(&window, protocol);
            if let Err(error) = context.update_settings(|settings| settings.clone_with_ssh = ssh) {
                tracing::warn!(%error, "could not save the clone protocol");
            }
        });
        let handle = self.handle.clone();
        window.on_show_clone(move |url| {
            let (Some(window), Some(context)) = (handle.window.upgrade(), context.upgrade()) else {
                return;
            };
            handle.show_clone(&window, &url, &context.settings().clone_root);
        });
        let handle = self.handle.clone();
        window.on_clone_url_edited(with_window(&handle, |handle, window, _: SharedString| {
            handle.update_clone_target(window);
        }));
        let handle = self.handle.clone();
        window.on_clone_destination_edited(with_window(
            &handle,
            |handle, window, _: SharedString| {
                handle.update_clone_target(window);
            },
        ));
        let handle = self.handle.clone();
        window.on_browse_clone_destination(move || {
            let Some(window) = handle.window.upgrade() else {
                return;
            };
            let current = PathBuf::from(window.get_clone_destination().as_str());
            let handle = handle.clone();
            pick_folder("Clone into folder", Some(&current), move |path| {
                if let Some(window) = handle.window.upgrade() {
                    window.set_clone_destination(SharedString::from(path.display().to_string()));
                    handle.update_clone_target(&window);
                }
            });
        });
        let handle = self.handle.clone();
        window.on_start_clone(move || {
            if let Some(window) = handle.window.upgrade() {
                handle.start_clone(&window);
            }
        });
        let handle = self.handle.clone();
        window.on_cancel_clone(move || {
            if let Some(window) = handle.window.upgrade() {
                handle.cancel_clone(&window);
            }
        });
    }
}
