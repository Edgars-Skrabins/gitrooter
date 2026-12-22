use std::path::Path;

use gitrooter_git::CommitId;

use crate::FileViewMode;
use crate::windows::repository::files::FileTarget;
use crate::windows::repository::workspace::{Command, Workspace};
use crate::windows::system_open::{Opened, open_file, open_folder, open_terminal};

impl Workspace {
    pub fn open_terminal(&self) {
        let path = self.work_dir();
        if let Err(error) = open_terminal(&path) {
            self.toasts
                .error("Could not open a terminal", &error.to_string(), "");
        }
    }

    pub fn open_folder(&self) {
        let path = self.work_dir();
        if let Err(error) = open_folder(&path) {
            self.toasts
                .error("Could not open the folder", &error.to_string(), "");
        }
    }

    pub fn open_diff_file(&self, folder: &Path, file: Option<String>) {
        let Some(file) = file else {
            return;
        };
        let path = folder.join(file);
        if !path.exists() {
            self.toasts.info(
                "File not found",
                "The file no longer exists in the working copy.",
            );
            return;
        }
        self.open_file(&path);
    }

    pub fn open_file(&self, path: &Path) {
        match open_file(path) {
            Ok(Opened::File) => {}
            Ok(Opened::Folder) => self.toasts.info(
                "Shown in its folder",
                "Opening this file would run it, so GitRooter only shows where it is.",
            ),
            Err(error) => {
                self.toasts
                    .error("Could not open the file", &error.to_string(), "");
            }
        }
    }

    pub fn show_file_history(
        &self,
        folder: &Path,
        revision: Option<CommitId>,
        path: Option<String>,
    ) {
        if let Some(path) = path {
            let target = FileTarget {
                revision,
                ..FileTarget::working_copy(folder, path)
            };
            self.request(Command::ShowFile {
                target,
                mode: FileViewMode::History,
            });
        }
    }

    pub fn show_launcher(&self) {
        let opened = match self.context() {
            Some(context) => context.open_launcher(),
            None => return,
        };
        if let Err(error) = opened {
            self.toasts
                .error("Could not open the launcher", &error.to_string(), "");
        }
    }

    pub fn show_update(&self) {
        let opened = match self.context() {
            Some(context) => context.open_update(),
            None => return,
        };
        if let Err(error) = opened {
            self.toasts
                .error("Could not open the launcher", &error.to_string(), "");
        }
    }

    pub fn open_settings(&self) {
        let opened = match self.context() {
            Some(context) => context.open_settings(),
            None => return,
        };
        if let Err(error) = opened {
            self.toasts
                .error("Could not open the settings", &error.to_string(), "");
        }
    }
}
