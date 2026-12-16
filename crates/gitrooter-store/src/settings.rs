use std::path::PathBuf;

use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::document::{load_document, save_document};
use crate::{Loaded, Result, StorePaths};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemePreference,
    pub clone_root: PathBuf,
    pub fetch_interval_minutes: u32,
    pub default_diff_context: u32,
    pub diff_ignore_whitespace: bool,
    pub git_executable: Option<PathBuf>,
    pub confirm_destructive: bool,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            clone_root: default_clone_root(),
            fetch_interval_minutes: 10,
            default_diff_context: 3,
            diff_ignore_whitespace: false,
            git_executable: None,
            confirm_destructive: true,
            extra: Map::new(),
        }
    }
}

impl Settings {
    pub fn load(paths: &StorePaths) -> Result<Loaded<Self>> {
        load_document(&paths.settings_file())
    }

    pub fn save(&self, paths: &StorePaths) -> Result<()> {
        save_document(&paths.settings_file(), self)
    }
}

pub fn default_clone_root() -> PathBuf {
    let home = BaseDirs::new()
        .map(|dirs| dirs.home_dir().to_path_buf())
        .unwrap_or_default();
    if cfg!(windows) {
        home.join("source").join("repos")
    } else {
        home.join("src")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn temp_paths(dir: &TempDir) -> StorePaths {
        StorePaths::new(dir.path().join("config"), dir.path().join("data"))
    }

    #[test]
    fn defaults_match_spec() {
        let settings = Settings::default();
        assert_eq!(settings.theme, ThemePreference::System);
        assert_eq!(settings.clone_root, default_clone_root());
        assert_eq!(settings.fetch_interval_minutes, 10);
        assert_eq!(settings.default_diff_context, 3);
        assert!(!settings.diff_ignore_whitespace);
        assert_eq!(settings.git_executable, None);
        assert!(settings.confirm_destructive);
    }

    #[test]
    fn default_clone_root_follows_platform() {
        let root = default_clone_root();
        if cfg!(windows) {
            assert!(root.ends_with(PathBuf::from("source").join("repos")));
        } else {
            assert!(root.ends_with("src"));
        }
    }

    #[test]
    fn missing_file_loads_defaults() {
        let dir = TempDir::new().unwrap();
        let loaded = Settings::load(&temp_paths(&dir)).unwrap();
        assert_eq!(loaded.value, Settings::default());
        assert_eq!(loaded.recovered, None);
    }

    #[test]
    fn settings_round_trip() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        let settings = Settings {
            theme: ThemePreference::Dark,
            clone_root: dir.path().join("clones"),
            fetch_interval_minutes: 0,
            default_diff_context: 8,
            diff_ignore_whitespace: true,
            git_executable: Some(dir.path().join("bin").join("git")),
            confirm_destructive: false,
            ..Settings::default()
        };
        settings.save(&paths).unwrap();
        assert!(paths.settings_file().is_file());
        assert_eq!(Settings::load(&paths).unwrap().value, settings);
    }

    #[test]
    fn file_format_is_stable() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        let settings = Settings {
            theme: ThemePreference::Light,
            ..Settings::default()
        };
        settings.save(&paths).unwrap();
        let raw: Value = serde_json::from_slice(&fs::read(paths.settings_file()).unwrap()).unwrap();
        assert_eq!(raw["version"], 1);
        assert_eq!(raw["theme"], "light");
        assert_eq!(raw["fetch_interval_minutes"], 10);
        assert_eq!(raw["confirm_destructive"], true);
        assert_eq!(raw["git_executable"], Value::Null);
    }

    #[test]
    fn unknown_fields_are_kept() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        fs::create_dir_all(paths.config_dir()).unwrap();
        fs::write(
            paths.settings_file(),
            r#"{"version":1,"theme":"dark","font_size":14}"#,
        )
        .unwrap();
        let mut settings = Settings::load(&paths).unwrap().value;
        assert_eq!(settings.theme, ThemePreference::Dark);
        assert_eq!(settings.fetch_interval_minutes, 10);
        settings.default_diff_context = 5;
        settings.save(&paths).unwrap();
        let raw: Value = serde_json::from_slice(&fs::read(paths.settings_file()).unwrap()).unwrap();
        assert_eq!(raw["font_size"], 14);
        assert_eq!(raw["default_diff_context"], 5);
    }

    #[test]
    fn corrupt_file_recovers_to_defaults() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        fs::create_dir_all(paths.config_dir()).unwrap();
        fs::write(paths.settings_file(), r#"{"version":1,"theme":"neon"}"#).unwrap();
        let loaded = Settings::load(&paths).unwrap();
        assert_eq!(loaded.value, Settings::default());
        let recovered = loaded.recovered.unwrap();
        assert!(recovered.backup.is_file());
        assert_eq!(Settings::load(&paths).unwrap().recovered, None);
    }
}
