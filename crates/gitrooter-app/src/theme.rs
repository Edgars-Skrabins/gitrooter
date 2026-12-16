use gitrooter_store::ThemePreference;
use slint::{ComponentHandle, Global};

use crate::{Theme, ThemeMode};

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_map_to_theme_modes() {
        assert_eq!(theme_mode(ThemePreference::System), ThemeMode::System);
        assert_eq!(theme_mode(ThemePreference::Light), ThemeMode::Light);
        assert_eq!(theme_mode(ThemePreference::Dark), ThemeMode::Dark);
    }
}
