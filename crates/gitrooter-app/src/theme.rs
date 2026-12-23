use std::time::Duration;

use gitrooter_store::{PalettePreference, Settings, ThemePreference};
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::window::Theme as FrameTheme;
use slint::{ComponentHandle, Global};

use crate::{Theme, ThemeMode, ThemePalette};

const FRAME_ATTEMPTS: u32 = 100;
const FRAME_DELAY: Duration = Duration::from_millis(20);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeChoice {
    pub mode: ThemeMode,
    pub palette: ThemePalette,
    pub text_size: f32,
}

impl From<&Settings> for ThemeChoice {
    fn from(settings: &Settings) -> ThemeChoice {
        ThemeChoice {
            mode: theme_mode(settings.theme),
            palette: theme_palette(settings.palette),
            text_size: settings.font_size as f32,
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
    }
}

pub fn apply_theme<C>(component: &C, choice: ThemeChoice)
where
    C: ComponentHandle,
    for<'a> Theme<'a>: Global<'a, C>,
{
    let theme = component.global::<Theme>();
    theme.invoke_choose(choice.mode, choice.palette);
    theme.invoke_resize_text(choice.text_size);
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
