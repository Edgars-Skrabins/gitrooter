use std::path::PathBuf;

use directories::BaseDirs;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::document::{load_document, save_document};
use crate::{Loaded, Result, RgbColor, StorePaths};

pub const MIN_FONT_SIZE: u32 = 12;
pub const MAX_FONT_SIZE: u32 = 18;
const DEFAULT_FONT_SIZE: u32 = 14;
pub const MAX_CORNER_RADIUS: u32 = 12;
const DEFAULT_CORNER_RADIUS: u32 = 6;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PalettePreference {
    #[default]
    Standard,
    HighContrast,
    Github,
    Coffee,
    Paper,
    Nature,
    Grey,
    Amber,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeFontPreference {
    #[default]
    System,
    JetbrainsMono,
    FiraMono,
    SourceCodePro,
    IbmPlexMono,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffStyle {
    #[default]
    Background,
    Text,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiffColors {
    pub added: Option<RgbColor>,
    pub removed: Option<RgbColor>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemePreference,
    pub palette: PalettePreference,
    #[serde(deserialize_with = "font_size")]
    pub font_size: u32,
    pub code_font: CodeFontPreference,
    #[serde(deserialize_with = "corner_radius")]
    pub corner_radius: u32,
    pub diff_style: DiffStyle,
    pub light_diff_colors: DiffColors,
    pub dark_diff_colors: DiffColors,
    pub clone_root: PathBuf,
    pub clone_with_ssh: bool,
    pub fetch_interval_minutes: u32,
    pub default_diff_context: u32,
    pub diff_ignore_whitespace: bool,
    pub git_executable: Option<PathBuf>,
    pub confirm_destructive: bool,
    pub check_for_updates: bool,
    pub show_shortcuts: bool,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            palette: PalettePreference::Standard,
            font_size: DEFAULT_FONT_SIZE,
            code_font: CodeFontPreference::System,
            corner_radius: DEFAULT_CORNER_RADIUS,
            diff_style: DiffStyle::Background,
            light_diff_colors: DiffColors::default(),
            dark_diff_colors: DiffColors::default(),
            clone_root: default_clone_root(),
            clone_with_ssh: false,
            fetch_interval_minutes: 10,
            default_diff_context: 3,
            diff_ignore_whitespace: false,
            git_executable: None,
            confirm_destructive: true,
            check_for_updates: true,
            show_shortcuts: true,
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

fn font_size<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<u32, D::Error> {
    u32::deserialize(deserializer).map(|size| size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE))
}

fn corner_radius<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<u32, D::Error> {
    u32::deserialize(deserializer).map(|radius| radius.min(MAX_CORNER_RADIUS))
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
    fn settings_round_trip() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        let settings = Settings {
            theme: ThemePreference::Dark,
            palette: PalettePreference::Coffee,
            font_size: 16,
            code_font: CodeFontPreference::FiraMono,
            corner_radius: 0,
            diff_style: DiffStyle::Text,
            dark_diff_colors: DiffColors {
                added: "#7ab8ff".parse().ok(),
                removed: None,
            },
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
            palette: PalettePreference::HighContrast,
            ..Settings::default()
        };
        settings.save(&paths).unwrap();
        let raw: Value = serde_json::from_slice(&fs::read(paths.settings_file()).unwrap()).unwrap();
        assert_eq!(raw["version"], 1);
        assert_eq!(raw["theme"], "light");
        assert_eq!(raw["palette"], "high_contrast");
        assert_eq!(raw["font_size"], 14);
        assert_eq!(raw["code_font"], "system");
        assert_eq!(raw["corner_radius"], 6);
        assert_eq!(raw["diff_style"], "background");
        assert_eq!(raw["light_diff_colors"]["added"], Value::Null);
        assert_eq!(raw["fetch_interval_minutes"], 10);
        assert_eq!(raw["confirm_destructive"], true);
        assert_eq!(raw["show_shortcuts"], true);
        assert_eq!(raw["git_executable"], Value::Null);
    }

    #[test]
    fn unknown_fields_are_kept() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        fs::create_dir_all(paths.config_dir()).unwrap();
        fs::write(
            paths.settings_file(),
            r#"{"version":1,"theme":"dark","future_option":14}"#,
        )
        .unwrap();
        let mut settings = Settings::load(&paths).unwrap().value;
        assert_eq!(settings.theme, ThemePreference::Dark);
        assert_eq!(settings.palette, PalettePreference::Standard);
        assert_eq!(settings.fetch_interval_minutes, 10);
        settings.default_diff_context = 5;
        settings.save(&paths).unwrap();
        let raw: Value = serde_json::from_slice(&fs::read(paths.settings_file()).unwrap()).unwrap();
        assert_eq!(raw["future_option"], 14);
        assert_eq!(raw["default_diff_context"], 5);
    }

    #[test]
    fn font_size_stays_within_its_limits() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        fs::create_dir_all(paths.config_dir()).unwrap();
        for (stored, read) in [(4, MIN_FONT_SIZE), (15, 15), (90, MAX_FONT_SIZE)] {
            let document = format!(r#"{{"version":1,"font_size":{stored}}}"#);
            fs::write(paths.settings_file(), document).unwrap();
            assert_eq!(Settings::load(&paths).unwrap().value.font_size, read);
        }
    }

    #[test]
    fn corner_radius_stays_within_its_limit() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        fs::create_dir_all(paths.config_dir()).unwrap();
        fs::write(paths.settings_file(), r#"{"version":1,"corner_radius":40}"#).unwrap();
        assert_eq!(
            Settings::load(&paths).unwrap().value.corner_radius,
            MAX_CORNER_RADIUS
        );
    }

    #[test]
    fn unknown_value_resets_only_its_own_setting() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        fs::create_dir_all(paths.config_dir()).unwrap();
        fs::write(
            paths.settings_file(),
            r#"{"version":1,"palette":"neon","theme":"dark","font_size":16}"#,
        )
        .unwrap();
        let loaded = Settings::load(&paths).unwrap();
        let expected = Settings {
            theme: ThemePreference::Dark,
            font_size: 16,
            ..Settings::default()
        };
        assert_eq!(loaded.value, expected);
        let recovered = loaded.recovered.unwrap();
        assert_eq!(recovered.unreadable, Some(vec!["palette".to_string()]));
        assert!(recovered.backup.is_file());
        assert_eq!(Settings::load(&paths).unwrap().recovered, None);
    }
}
