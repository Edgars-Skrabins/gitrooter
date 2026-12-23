use std::path::PathBuf;

use gitrooter_store::{MAX_FONT_SIZE, MIN_FONT_SIZE, PalettePreference, Settings, ThemePreference};

const MAX_FETCH_INTERVAL: u32 = 24 * 60;
const MAX_DIFF_CONTEXT: u32 = 100;
const THEMES: [ThemePreference; 3] = [
    ThemePreference::System,
    ThemePreference::Light,
    ThemePreference::Dark,
];
const PALETTES: [PalettePreference; 7] = [
    PalettePreference::Standard,
    PalettePreference::HighContrast,
    PalettePreference::Github,
    PalettePreference::Coffee,
    PalettePreference::Paper,
    PalettePreference::Nature,
    PalettePreference::Grey,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsInput {
    pub theme_index: usize,
    pub palette_index: usize,
    pub font_size_index: usize,
    pub clone_root: String,
    pub fetch_interval: String,
    pub diff_context: String,
    pub ignore_whitespace: bool,
    pub git_executable: String,
    pub confirm_destructive: bool,
    pub check_for_updates: bool,
}

pub fn settings_input(settings: &Settings) -> SettingsInput {
    SettingsInput {
        theme_index: THEMES
            .iter()
            .position(|theme| *theme == settings.theme)
            .unwrap_or_default(),
        palette_index: PALETTES
            .iter()
            .position(|palette| *palette == settings.palette)
            .unwrap_or_default(),
        font_size_index: (MIN_FONT_SIZE..=MAX_FONT_SIZE)
            .position(|size| size == settings.font_size)
            .unwrap_or_default(),
        clone_root: settings.clone_root.display().to_string(),
        fetch_interval: settings.fetch_interval_minutes.to_string(),
        diff_context: settings.default_diff_context.to_string(),
        ignore_whitespace: settings.diff_ignore_whitespace,
        git_executable: settings
            .git_executable
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default(),
        confirm_destructive: settings.confirm_destructive,
        check_for_updates: settings.check_for_updates,
    }
}

pub fn apply_input(settings: &mut Settings, input: &SettingsInput) -> Result<(), String> {
    let clone_root = input.clone_root.trim();
    if clone_root.is_empty() {
        return Err("Choose a folder for new clones.".to_string());
    }
    let fetch_interval =
        parse_number(&input.fetch_interval, MAX_FETCH_INTERVAL).ok_or_else(|| {
            format!("Fetch interval must be a whole number from 0 to {MAX_FETCH_INTERVAL}.")
        })?;
    let diff_context = parse_number(&input.diff_context, MAX_DIFF_CONTEXT).ok_or_else(|| {
        format!("Diff context must be a whole number from 0 to {MAX_DIFF_CONTEXT}.")
    })?;
    let git_executable = input.git_executable.trim();
    let git_executable = (!git_executable.is_empty()).then(|| PathBuf::from(git_executable));
    if let Some(executable) = &git_executable
        && !executable.is_file()
    {
        return Err(format!("{} is not a file.", executable.display()));
    }
    apply_theme_input(settings, input);
    settings.clone_root = PathBuf::from(clone_root);
    settings.fetch_interval_minutes = fetch_interval;
    settings.default_diff_context = diff_context;
    settings.diff_ignore_whitespace = input.ignore_whitespace;
    settings.git_executable = git_executable;
    settings.confirm_destructive = input.confirm_destructive;
    settings.check_for_updates = input.check_for_updates;
    Ok(())
}

pub fn apply_theme_input(settings: &mut Settings, input: &SettingsInput) {
    settings.theme = THEMES.get(input.theme_index).copied().unwrap_or_default();
    settings.palette = PALETTES
        .get(input.palette_index)
        .copied()
        .unwrap_or_default();
    settings.font_size = (MIN_FONT_SIZE..=MAX_FONT_SIZE)
        .nth(input.font_size_index)
        .unwrap_or(settings.font_size);
}

fn parse_number(text: &str, max: u32) -> Option<u32> {
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|value| *value <= max)
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn input_round_trips_through_settings() {
        let mut settings = Settings::default();
        settings.theme = ThemePreference::Dark;
        settings.palette = PalettePreference::Paper;
        settings.font_size = 17;
        settings.fetch_interval_minutes = 0;
        let input = settings_input(&settings);
        assert_eq!(input.theme_index, 2);
        assert_eq!(input.palette_index, 4);
        assert_eq!(input.font_size_index, 5);
        assert_eq!(input.fetch_interval, "0");
        assert_eq!(input.git_executable, "");
        let mut applied = Settings::default();
        apply_input(&mut applied, &input).unwrap();
        assert_eq!(applied, settings);
    }

    #[test]
    fn fields_are_trimmed_and_applied() {
        let dir = TempDir::new().unwrap();
        let git = dir.path().join("git.exe");
        std::fs::write(&git, "").unwrap();
        let mut settings = Settings::default();
        let input = SettingsInput {
            theme_index: 1,
            palette_index: 1,
            font_size_index: 0,
            clone_root: "  D:\\clones ".to_string(),
            fetch_interval: " 15 ".to_string(),
            diff_context: "5".to_string(),
            ignore_whitespace: true,
            git_executable: git.display().to_string(),
            confirm_destructive: false,
            check_for_updates: false,
        };
        apply_input(&mut settings, &input).unwrap();
        assert_eq!(settings.theme, ThemePreference::Light);
        assert_eq!(settings.palette, PalettePreference::HighContrast);
        assert_eq!(settings.font_size, MIN_FONT_SIZE);
        assert_eq!(settings.clone_root, PathBuf::from("D:\\clones"));
        assert_eq!(settings.fetch_interval_minutes, 15);
        assert_eq!(settings.default_diff_context, 5);
        assert!(settings.diff_ignore_whitespace);
        assert_eq!(settings.git_executable, Some(git));
        assert!(!settings.confirm_destructive);
        assert!(!settings.check_for_updates);
    }

    #[test]
    fn invalid_input_is_rejected_without_changes() {
        let valid = settings_input(&Settings::default());
        let cases = [
            SettingsInput {
                clone_root: "  ".to_string(),
                ..valid.clone()
            },
            SettingsInput {
                fetch_interval: "ten".to_string(),
                ..valid.clone()
            },
            SettingsInput {
                fetch_interval: "1441".to_string(),
                ..valid.clone()
            },
            SettingsInput {
                diff_context: "-1".to_string(),
                ..valid.clone()
            },
            SettingsInput {
                git_executable: "Z:\\missing\\git.exe".to_string(),
                ..valid.clone()
            },
        ];
        for input in cases {
            let mut settings = Settings::default();
            assert!(apply_input(&mut settings, &input).is_err(), "{input:?}");
            assert_eq!(settings, Settings::default());
        }
    }
}
