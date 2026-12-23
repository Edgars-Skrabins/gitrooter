use std::path::PathBuf;
use std::rc::{Rc, Weak};

use slint::SharedString;

use super::LauncherController;
use super::launcher_handle::{LauncherHandle, parse_id, with_id, with_window};
use crate::Tone;
use crate::app_context::AppContext;
use crate::windows::file_picker::pick_folder;

impl LauncherController {
    pub(super) fn wire_repositories(&self, context: Weak<AppContext>) {
        let window = &self.window;
        let handle = self.handle.clone();
        window.on_repository_query_changed(with_window(
            &handle,
            |handle, window, query: SharedString| {
                handle.set_query(window, &query);
            },
        ));
        let handle = self.handle.clone();
        window.on_path_chars_changed(with_window(&handle, |handle, window, chars: i32| {
            handle.set_path_chars(window, usize::try_from(chars).unwrap_or_default());
        }));
        let handle = self.handle.clone();
        window.on_add_local(move || {
            let handle = handle.clone();
            pick_folder("Add a local repository", None, move |path| {
                handle.add_local(path)
            });
        });
        let handle = self.handle.clone();
        let settings_context = context.clone();
        window.on_new_repository(move || {
            let handle = handle.clone();
            let start = settings_context
                .upgrade()
                .map(|context| context.settings().clone_root);
            pick_folder(
                "Choose a folder for the new repository",
                start.as_deref(),
                move |path| handle.create_repository(path),
            );
        });
        let handle = self.handle.clone();
        let open_context = context.clone();
        window.on_open_repository(with_window(&handle, move |handle, _, id: SharedString| {
            let Some(context) = open_context.upgrade() else {
                return;
            };
            open_repository(handle, &context, &id);
        }));
        let handle = self.handle.clone();
        window.on_toggle_pin(with_id(&handle, |handle, _, id| handle.toggle_pin(id)));
        let handle = self.handle.clone();
        window.on_open_folder(with_id(&handle, |handle, _, id| handle.open_folder(id)));
        let handle = self.handle.clone();
        window.on_remove_repository(with_id(&handle, |handle, _, id| handle.remove(id)));
        let handle = self.handle.clone();
        window.on_locate_repository(with_id(&handle, |handle, _, id| {
            let start = handle
                .path_of(id)
                .and_then(|path| path.parent().map(PathBuf::from));
            let handle = handle.clone();
            pick_folder("Locate the repository", start.as_deref(), move |path| {
                handle.locate(id, path)
            });
        }));
        let handle = self.handle.clone();
        window.on_move_in_group(move |id, neighbour, after| {
            if let (Some(id), Some(neighbour)) = (parse_id(&id), parse_id(&neighbour)) {
                handle.move_in_group(id, neighbour, after);
            }
        });
        let group_context = context.clone();
        window.on_open_group(move |group| {
            if let Some(context) = group_context.upgrade() {
                context.open_group(&group);
            }
        });
        let handle = self.handle.clone();
        window.on_save_group(move |id, group| {
            if let Some(id) = parse_id(&id) {
                handle.set_group(id, &group);
            }
        });
    }
}

fn open_repository(handle: &LauncherHandle, context: &Rc<AppContext>, id: &str) {
    let Some(id) = parse_id(id) else {
        return;
    };
    let Some(path) = handle.path_of(id) else {
        return;
    };
    if let Err(error) = context.open_repository(&path) {
        tracing::error!(%error, path = %path.display(), "could not open the repository");
        handle.notify(
            Tone::Danger,
            "Could not open the repository",
            &error.to_string(),
        );
    }
}
