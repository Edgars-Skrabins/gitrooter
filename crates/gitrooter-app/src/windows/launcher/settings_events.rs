use std::path::PathBuf;
use std::rc::Weak;

use slint::{ComponentHandle, SharedString};

use super::LauncherController;
use super::file_picker::{pick_file, pick_folder};
use super::launcher_handle::LauncherHandle;
use super::settings_form::{SettingsInput, apply_input, apply_theme_input, settings_input};
use crate::app_context::AppContext;
use crate::theme::{ThemeChoice, apply_theme};
use crate::{LauncherSettings, LauncherWindow, Tone};

impl LauncherController {
    pub(super) fn wire_settings(&self, context: Weak<AppContext>) {
        let window = &self.window;
        let weak = window.as_weak();
        let open_context = context.clone();
        window.on_open_settings(move || {
            let (Some(window), Some(context)) = (weak.upgrade(), open_context.upgrade()) else {
                return;
            };
            window.set_settings(view_settings(&settings_input(&context.settings())));
            window.set_settings_error(SharedString::new());
            window.set_settings_tab(0);
            window.set_settings_open(true);
        });
        let weak = window.as_weak();
        window.on_browse_settings_clone_root(move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let current = PathBuf::from(window.get_settings().clone_root.as_str());
            let weak = weak.clone();
            pick_folder("Clone new repositories into", Some(&current), move |path| {
                if let Some(window) = weak.upgrade() {
                    let mut settings = window.get_settings();
                    settings.clone_root = SharedString::from(path.display().to_string());
                    window.set_settings(settings);
                }
            });
        });
        let weak = window.as_weak();
        window.on_browse_git_executable(move || {
            let weak = weak.clone();
            pick_file("Choose the Git executable", None, move |path| {
                if let Some(window) = weak.upgrade() {
                    let mut settings = window.get_settings();
                    settings.git_executable = SharedString::from(path.display().to_string());
                    window.set_settings(settings);
                }
            });
        });
        let weak = window.as_weak();
        let preview_context = context.clone();
        window.on_preview_theme(move |form| {
            if let (Some(window), Some(context)) = (weak.upgrade(), preview_context.upgrade()) {
                let mut settings = context.settings();
                apply_theme_input(&mut settings, &input_from_view(&form));
                apply_theme(&window, ThemeChoice::from(&settings));
            }
        });
        let weak = window.as_weak();
        let saved_context = context.clone();
        window.on_restore_theme(move || {
            if let (Some(window), Some(context)) = (weak.upgrade(), saved_context.upgrade()) {
                apply_theme(&window, context.theme());
            }
        });
        let handle = self.handle.clone();
        let weak = window.as_weak();
        window.on_save_settings(move |form| {
            let (Some(window), Some(context)) = (weak.upgrade(), context.upgrade()) else {
                return;
            };
            save_settings(&handle, &window, &context, &form);
        });
    }
}

fn save_settings(
    handle: &LauncherHandle,
    window: &LauncherWindow,
    context: &AppContext,
    form: &LauncherSettings,
) {
    let previous = context.settings();
    let mut updated = previous.clone();
    if let Err(message) = apply_input(&mut updated, &input_from_view(form)) {
        window.set_settings_error(SharedString::from(message));
        return;
    }
    if let Err(error) = context.update_settings(|settings| *settings = updated.clone()) {
        window.set_settings_error(SharedString::from(error.to_string()));
        return;
    }
    window.set_settings_open(false);
    window.invoke_focus_content();
    if previous.git_executable != updated.git_executable {
        handle.notify(
            Tone::Info,
            "Settings saved",
            "The new Git executable is used after GitRooter restarts.",
        );
    }
}

fn view_settings(input: &SettingsInput) -> LauncherSettings {
    LauncherSettings {
        theme_index: i32::try_from(input.theme_index).unwrap_or_default(),
        palette_index: i32::try_from(input.palette_index).unwrap_or_default(),
        font_size_index: i32::try_from(input.font_size_index).unwrap_or_default(),
        clone_root: SharedString::from(input.clone_root.as_str()),
        fetch_interval: SharedString::from(input.fetch_interval.as_str()),
        diff_context: SharedString::from(input.diff_context.as_str()),
        ignore_whitespace: input.ignore_whitespace,
        git_executable: SharedString::from(input.git_executable.as_str()),
        confirm_destructive: input.confirm_destructive,
        check_for_updates: input.check_for_updates,
    }
}

fn input_from_view(form: &LauncherSettings) -> SettingsInput {
    SettingsInput {
        theme_index: usize::try_from(form.theme_index).unwrap_or_default(),
        palette_index: usize::try_from(form.palette_index).unwrap_or_default(),
        font_size_index: usize::try_from(form.font_size_index).unwrap_or_default(),
        clone_root: form.clone_root.to_string(),
        fetch_interval: form.fetch_interval.to_string(),
        diff_context: form.diff_context.to_string(),
        ignore_whitespace: form.ignore_whitespace,
        git_executable: form.git_executable.to_string(),
        confirm_destructive: form.confirm_destructive,
        check_for_updates: form.check_for_updates,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_view_round_trips() {
        let input = settings_input(&gitrooter_store::Settings::default());
        assert_eq!(input_from_view(&view_settings(&input)), input);
    }
}
