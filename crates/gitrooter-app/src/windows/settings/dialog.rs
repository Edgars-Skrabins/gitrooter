use std::path::PathBuf;
use std::rc::Rc;

use gitrooter_store::Settings;
use slint::{ComponentHandle, Global, SharedString};

use super::SettingsHandle;
use super::form::{
    SettingsInput, apply_input, apply_theme_input, is_color_choice, reset_theme_input,
    settings_input,
};
use crate::app_context::AppContext;
use crate::theme::ThemeChoice;
use crate::windows::file_picker::{pick_file, pick_folder};
use crate::windows::toasts::Toasts;
use crate::{SettingsForm, SettingsState, Tone};

const GENERAL_TAB: i32 = 0;
const AUTH_TAB: i32 = 2;

pub fn wire<C>(state: &SettingsState, handle: &SettingsHandle<C>)
where
    C: ComponentHandle + 'static,
    for<'a> SettingsState<'a>: Global<'a, C>,
{
    state.on_show(handle.handler(|state, context| open(state, context, GENERAL_TAB)));
    state.on_show_accounts(handle.handler(|state, context| open(state, context, AUTH_TAB)));
    let folder_handle = handle.clone();
    state.on_browse_clone_root(handle.handler(move |state, _| {
        let current = PathBuf::from(state.get_form().clone_root.as_str());
        let handle = folder_handle.clone();
        pick_folder("Clone new repositories into", Some(&current), move |path| {
            handle.with(|state, _| {
                let mut form = state.get_form();
                form.clone_root = SharedString::from(path.display().to_string());
                state.set_form(form);
            });
        });
    }));
    let file_handle = handle.clone();
    state.on_browse_git_executable(move || {
        let handle = file_handle.clone();
        pick_file("Choose the Git executable", None, move |path| {
            handle.with(|state, _| {
                let mut form = state.get_form();
                form.git_executable = SharedString::from(path.display().to_string());
                state.set_form(form);
            });
        });
    });
    let preview_handle = handle.clone();
    state.on_preview(move |form| {
        preview_handle.with(|_, context| preview(context, &input_from_view(&form)));
    });
    state.on_color_valid(|text| is_color_choice(&text));
    state.on_reset_appearance(handle.handler(|state, context| {
        let input = reset_theme_input(&input_from_view(&state.get_form()));
        state.set_form(view_settings(&input));
        preview(context, &input);
    }));
    state.on_cancelled(handle.handler(|state, context| {
        state.set_open(false);
        context.show_theme(context.theme());
    }));
    let save_handle = handle.clone();
    state.on_save(move |form| {
        save_handle.with(|state, context| save(state, context, &save_handle.toasts, &form));
    });
}

fn preview(context: &AppContext, input: &SettingsInput) {
    let mut settings = context.settings();
    apply_theme_input(&mut settings, input);
    context.show_theme(ThemeChoice::from(&settings));
}

fn open(state: &SettingsState, context: &AppContext, tab: i32) {
    if context.focus_open_settings() {
        return;
    }
    state.set_form(view_settings(&settings_input(&context.settings())));
    state.set_defaults(view_settings(&settings_input(&Settings::default())));
    state.set_error(SharedString::new());
    state.set_tab(tab);
    state.set_open(true);
}

fn save(state: &SettingsState, context: &AppContext, toasts: &Rc<Toasts>, form: &SettingsForm) {
    let previous = context.settings();
    let mut updated = previous.clone();
    if let Err(message) = apply_input(&mut updated, &input_from_view(form)) {
        state.set_error(SharedString::from(message));
        return;
    }
    context.update_settings(toasts, |settings| *settings = updated.clone());
    state.set_open(false);
    if previous.git_executable != updated.git_executable {
        toasts.notify(
            Tone::Info,
            "Settings saved",
            "The new Git executable is used after GitRooter restarts.",
        );
    }
}

fn view_settings(input: &SettingsInput) -> SettingsForm {
    SettingsForm {
        theme_index: i32::try_from(input.theme_index).unwrap_or_default(),
        palette_index: i32::try_from(input.palette_index).unwrap_or_default(),
        font_size_index: i32::try_from(input.font_size_index).unwrap_or_default(),
        code_font_index: i32::try_from(input.code_font_index).unwrap_or_default(),
        corner_radius: i32::try_from(input.corner_radius).unwrap_or_default(),
        diff_text_only: input.diff_text_only,
        light_added: SharedString::from(input.light_added.as_str()),
        light_removed: SharedString::from(input.light_removed.as_str()),
        dark_added: SharedString::from(input.dark_added.as_str()),
        dark_removed: SharedString::from(input.dark_removed.as_str()),
        clone_root: SharedString::from(input.clone_root.as_str()),
        fetch_interval: SharedString::from(input.fetch_interval.as_str()),
        diff_context: SharedString::from(input.diff_context.as_str()),
        ignore_whitespace: input.ignore_whitespace,
        git_executable: SharedString::from(input.git_executable.as_str()),
        confirm_destructive: input.confirm_destructive,
        check_for_updates: input.check_for_updates,
        show_shortcuts: input.show_shortcuts,
    }
}

fn input_from_view(form: &SettingsForm) -> SettingsInput {
    SettingsInput {
        theme_index: usize::try_from(form.theme_index).unwrap_or_default(),
        palette_index: usize::try_from(form.palette_index).unwrap_or_default(),
        font_size_index: usize::try_from(form.font_size_index).unwrap_or_default(),
        code_font_index: usize::try_from(form.code_font_index).unwrap_or_default(),
        corner_radius: u32::try_from(form.corner_radius).unwrap_or_default(),
        diff_text_only: form.diff_text_only,
        light_added: form.light_added.to_string(),
        light_removed: form.light_removed.to_string(),
        dark_added: form.dark_added.to_string(),
        dark_removed: form.dark_removed.to_string(),
        clone_root: form.clone_root.to_string(),
        fetch_interval: form.fetch_interval.to_string(),
        diff_context: form.diff_context.to_string(),
        ignore_whitespace: form.ignore_whitespace,
        git_executable: form.git_executable.to_string(),
        confirm_destructive: form.confirm_destructive,
        check_for_updates: form.check_for_updates,
        show_shortcuts: form.show_shortcuts,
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
