use std::path::{Path, PathBuf};

use directories::ProjectDirs;

use crate::{Error, Result};

const SETTINGS_FILE: &str = "settings.json";
const REPOSITORIES_FILE: &str = "repositories.json";
const WINDOW_STATE_FILE: &str = "window-state.json";
const LOG_DIR: &str = "logs";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorePaths {
    config_dir: PathBuf,
    data_dir: PathBuf,
}

impl StorePaths {
    pub fn new(config_dir: impl Into<PathBuf>, data_dir: impl Into<PathBuf>) -> Self {
        Self {
            config_dir: config_dir.into(),
            data_dir: data_dir.into(),
        }
    }

    pub fn locate() -> Result<Self> {
        let dirs =
            ProjectDirs::from("dev", "gitrooter", "GitRooter").ok_or(Error::NoHomeDirectory)?;
        Ok(Self::new(dirs.config_dir(), dirs.data_dir()))
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join(SETTINGS_FILE)
    }

    pub fn repositories_file(&self) -> PathBuf {
        self.config_dir.join(REPOSITORIES_FILE)
    }

    pub fn window_state_file(&self) -> PathBuf {
        self.data_dir.join(WINDOW_STATE_FILE)
    }

    pub fn log_dir(&self) -> PathBuf {
        self.data_dir.join(LOG_DIR)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_live_in_their_folders() {
        let paths = StorePaths::new("config", "data");
        assert_eq!(
            paths.settings_file(),
            Path::new("config").join("settings.json")
        );
        assert_eq!(
            paths.repositories_file(),
            Path::new("config").join("repositories.json")
        );
        assert_eq!(
            paths.window_state_file(),
            Path::new("data").join("window-state.json")
        );
        assert_eq!(paths.log_dir(), Path::new("data").join("logs"));
    }
}
