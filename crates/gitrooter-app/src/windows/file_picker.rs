use std::future::Future;
use std::path::{Path, PathBuf};

use rfd::{AsyncFileDialog, FileHandle};

pub fn pick_folder(title: &str, start: Option<&Path>, then: impl FnOnce(PathBuf) + 'static) {
    let dialog = dialog(title, start);
    run(dialog.pick_folder(), then);
}

pub fn pick_file(title: &str, start: Option<&Path>, then: impl FnOnce(PathBuf) + 'static) {
    let dialog = dialog(title, start);
    run(dialog.pick_file(), then);
}

fn dialog(title: &str, start: Option<&Path>) -> AsyncFileDialog {
    let dialog = AsyncFileDialog::new().set_title(title);
    match start.filter(|dir| dir.is_dir()) {
        Some(dir) => dialog.set_directory(dir),
        None => dialog,
    }
}

fn run(
    picked: impl Future<Output = Option<FileHandle>> + 'static,
    then: impl FnOnce(PathBuf) + 'static,
) {
    let spawned = slint::spawn_local(async move {
        if let Some(handle) = picked.await {
            then(handle.path().to_path_buf());
        }
    });
    if let Err(error) = spawned {
        tracing::error!(%error, "could not show the file dialog");
    }
}
