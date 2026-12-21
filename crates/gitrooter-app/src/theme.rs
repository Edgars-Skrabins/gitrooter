use std::time::Duration;

use gitrooter_store::ThemePreference;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::window::Theme as FrameTheme;
use slint::{ComponentHandle, Global};

use crate::{Theme, ThemeMode};

const FRAME_ATTEMPTS: u32 = 100;
const FRAME_DELAY: Duration = Duration::from_millis(20);

pub fn theme_mode(preference: ThemePreference) -> ThemeMode {
    match preference {
        ThemePreference::System => ThemeMode::System,
        ThemePreference::Light => ThemeMode::Light,
        ThemePreference::Dark => ThemeMode::Dark,
    }
}

pub fn apply_theme<C>(component: &C, mode: ThemeMode)
where
    C: ComponentHandle,
    for<'a> Theme<'a>: Global<'a, C>,
{
    component.global::<Theme>().set_mode(mode);
    apply_frame_theme(component.window(), mode);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_map_to_theme_modes() {
        assert_eq!(theme_mode(ThemePreference::System), ThemeMode::System);
        assert_eq!(theme_mode(ThemePreference::Light), ThemeMode::Light);
        assert_eq!(theme_mode(ThemePreference::Dark), ThemeMode::Dark);
        assert_eq!(frame_theme(ThemeMode::System), None);
        assert_eq!(frame_theme(ThemeMode::Light), Some(FrameTheme::Light));
        assert_eq!(frame_theme(ThemeMode::Dark), Some(FrameTheme::Dark));
    }
}
