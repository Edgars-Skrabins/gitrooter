use std::time::Duration;

use gitrooter_store::{
    CodeFontPreference, DiffStyle, PalettePreference, RgbColor, Settings, ThemePreference,
};
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::window::Theme as FrameTheme;
use slint::{Color, ComponentHandle, Global};

use crate::{CodeFont, DiffColorChoice, Theme, ThemeMode, ThemePalette};

const FRAME_ATTEMPTS: u32 = 100;
const FRAME_DELAY: Duration = Duration::from_millis(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorChoice {
    pub light: Option<RgbColor>,
    pub dark: Option<RgbColor>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeChoice {
    pub mode: ThemeMode,
    pub palette: ThemePalette,
    pub text_size: f32,
    pub code_font: CodeFont,
    pub corner_radius: f32,
    pub diff_text_only: bool,
    pub added: ColorChoice,
    pub removed: ColorChoice,
}

impl From<&Settings> for ThemeChoice {
    fn from(settings: &Settings) -> ThemeChoice {
        ThemeChoice {
            mode: theme_mode(settings.theme),
            palette: theme_palette(settings.palette),
            text_size: settings.font_size as f32,
            code_font: code_font(settings.code_font),
            corner_radius: settings.corner_radius as f32,
            diff_text_only: settings.diff_style == DiffStyle::Text,
            added: ColorChoice {
                light: settings.light_diff_colors.added,
                dark: settings.dark_diff_colors.added,
            },
            removed: ColorChoice {
                light: settings.light_diff_colors.removed,
                dark: settings.dark_diff_colors.removed,
            },
        }
    }
}

fn theme_mode(preference: ThemePreference) -> ThemeMode {
    match preference {
        ThemePreference::System => ThemeMode::System,
        ThemePreference::Light => ThemeMode::Light,
        ThemePreference::Dark => ThemeMode::Dark,
    }
}

fn theme_palette(preference: PalettePreference) -> ThemePalette {
    match preference {
        PalettePreference::Standard => ThemePalette::Standard,
        PalettePreference::HighContrast => ThemePalette::HighContrast,
        PalettePreference::Github => ThemePalette::Github,
        PalettePreference::Coffee => ThemePalette::Coffee,
        PalettePreference::Paper => ThemePalette::Paper,
        PalettePreference::Nature => ThemePalette::Nature,
        PalettePreference::Grey => ThemePalette::Grey,
        PalettePreference::Amber => ThemePalette::Amber,
    }
}

fn code_font(preference: CodeFontPreference) -> CodeFont {
    match preference {
        CodeFontPreference::System => CodeFont::System,
        CodeFontPreference::JetbrainsMono => CodeFont::JetbrainsMono,
        CodeFontPreference::FiraMono => CodeFont::FiraMono,
        CodeFontPreference::SourceCodePro => CodeFont::SourceCodePro,
        CodeFontPreference::IbmPlexMono => CodeFont::IbmPlexMono,
    }
}

fn view_color(color: Option<RgbColor>) -> Color {
    color.map_or(Color::default(), |color| {
        Color::from_rgb_u8(color.red, color.green, color.blue)
    })
}

pub fn apply_theme<C>(component: &C, choice: ThemeChoice)
where
    C: ComponentHandle,
    for<'a> Theme<'a>: Global<'a, C>,
{
    let theme = component.global::<Theme>();
    theme.invoke_choose(choice.mode, choice.palette);
    theme.invoke_resize_text(choice.text_size);
    theme.invoke_choose_code_font(choice.code_font);
    theme.invoke_round_corners(choice.corner_radius);
    theme.invoke_color_diffs(
        choice.diff_text_only,
        DiffColorChoice {
            light_added: view_color(choice.added.light),
            light_removed: view_color(choice.removed.light),
            dark_added: view_color(choice.added.dark),
            dark_removed: view_color(choice.removed.dark),
        },
    );
    apply_frame_theme(component.window(), choice.mode);
}

pub fn apply_frame_theme_when_shown<C: ComponentHandle + 'static>(component: &C, mode: ThemeMode) {
    retry_frame_theme(component, mode, FRAME_ATTEMPTS);
}

fn retry_frame_theme<C: ComponentHandle + 'static>(component: &C, mode: ThemeMode, attempts: u32) {
    let weak = component.as_weak();
    slint::Timer::single_shot(FRAME_DELAY, move || {
        if let Some(component) = weak.upgrade()
            && !apply_frame_theme(component.window(), mode)
            && attempts > 1
        {
            retry_frame_theme(&component, mode, attempts - 1);
        }
    });
}

fn apply_frame_theme(window: &slint::Window, mode: ThemeMode) -> bool {
    window
        .with_winit_window(|window| window.set_theme(frame_theme(mode)))
        .is_some()
}

fn frame_theme(mode: ThemeMode) -> Option<FrameTheme> {
    match mode {
        ThemeMode::System => None,
        ThemeMode::Light => Some(FrameTheme::Light),
        ThemeMode::Dark => Some(FrameTheme::Dark),
    }
}
