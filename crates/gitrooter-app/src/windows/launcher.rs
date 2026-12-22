mod cloning;
mod file_picker;
mod github;
mod launcher_handle;
mod local_repository;
mod path_display;
mod remote_rows;
mod repositories;
mod repository_rows;
mod settings_form;
mod updating;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use gitrooter_store::CorruptFile;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, SharedString, Timer, TimerMode};
use uuid::Uuid;

use self::file_picker::{pick_file, pick_folder};
use self::launcher_handle::{LauncherHandle, LauncherState, parse_id};
use self::settings_form::{SettingsInput, apply_input, apply_theme_input, settings_input};
use crate::app_context::AppContext;
use crate::github_address::Protocol;
use crate::theme::{ThemeChoice, apply_theme};
use crate::windows::WindowController;
use crate::windows::system_open::open_address;
use crate::windows::toasts::Toasts;
use crate::{LauncherSettings, LauncherWindow, Tone};

const NEW_TOKEN_PAGE: &str =
    "https://github.com/settings/tokens/new?scopes=repo&description=GitRooter";
const CLOCK_INTERVAL: Duration = Duration::from_secs(60);
const DEFAULT_PATH_CHARS: usize = 48;

pub struct LauncherController {
    window: LauncherWindow,
    handle: LauncherHandle,
    clock: Timer,
}

impl LauncherController {
    pub fn new(context: &Rc<AppContext>) -> anyhow::Result<Rc<Self>> {
        let window = LauncherWindow::new()?;
        apply_theme(&window, context.theme());
        window.set_version(SharedString::from(env!("CARGO_PKG_VERSION")));
        let handle = LauncherHandle {
            window: window.as_weak(),
            state: Rc::new(RefCell::new(LauncherState {
                path_chars: DEFAULT_PATH_CHARS,
                ..LauncherState::default()
            })),
            toasts: Toasts::new(),
            runtime: context.runtime().clone(),
            git: context.git().clone(),
            registry: Arc::clone(context.registry()),
            github: Arc::clone(context.github()),
        };
        let controller = Rc::new(Self {
            window,
            handle,
            clock: Timer::default(),
        });
        controller
            .window
            .set_toasts(controller.handle.toasts.model());
        controller.wire_toasts();
        controller.wire_repositories(Rc::downgrade(context));
        controller.wire_github(Rc::downgrade(context));
        controller.wire_settings(Rc::downgrade(context));
        controller.wire_updates(Rc::downgrade(context));
        controller.show_update(context.update_view());
        controller.wire_closing();
        controller.start_clock();
        controller.handle.reload_repositories(&controller.window);
        controller.handle.check_account(&controller.window);
        if let Some(executable) = context.unusable_git() {
            controller.notify(
                Tone::Warning,
                "The Git in your settings could not be used",
                &format!(
                    "{} did not start or is too old, so the Git on the PATH is used instead.",
                    executable.display()
                ),
            );
        }
        if let Some(notice) = recovery_notice(context.recoveries()) {
            controller.notify(Tone::Warning, "Some settings were reset", &notice);
        }
        Ok(controller)
    }

    pub fn notify(&self, tone: Tone, title: &str, message: &str) {
        self.handle.notify(tone, title, message);
    }

    pub fn repositories_changed(&self) {
        self.handle.reload_repositories(&self.window);
    }

    pub fn open_settings(&self) {
        if !self.window.get_settings_open() {
            self.window.invoke_open_settings();
        }
    }

    pub fn close_requested(&self) -> bool {
        let closing = self.handle.state().closing;
        let decision = close_decision(closing, self.window.get_clone_running());
        match decision {
            CloseDecision::Close => true,
            CloseDecision::Wait => false,
            CloseDecision::Confirm(message) => {
                self.window
                    .set_close_confirm_message(SharedString::from(message));
                self.window.set_close_confirm_open(true);
                false
            }
        }
    }

    fn wire_toasts(&self) {
        let toasts = Rc::clone(&self.handle.toasts);
        self.window.on_toast_dismissed(move |id| toasts.dismiss(id));
    }

    fn wire_closing(&self) {
        let handle = self.handle.clone();
        self.window.on_close_confirmed(move || {
            let Some(window) = handle.window.upgrade() else {
                return;
            };
            handle.state().closing = true;
            handle.cancel_all();
            window.set_close_confirm_open(false);
            if window.get_clone_running() {
                window.set_clone_open(true);
                window.set_clone_phase(SharedString::from("Cancelling…"));
                window.set_clone_progress_known(false);
            }
            window.window().dispatch_event(WindowEvent::CloseRequested);
        });
    }

    fn wire_repositories(&self, context: Weak<AppContext>) {
        let window = &self.window;
        let handle = self.handle.clone();
        window.on_repository_query_changed(with_window(
            &handle,
            |handle, window, query: SharedString| {
                handle.set_query(window, &query);
            },
        ));
        let handle = self.handle.clone();
        window.on_path_chars_changed(with_window(&handle, |handle, window, chars: i32| {
            handle.set_path_chars(window, usize::try_from(chars).unwrap_or_default());
        }));
        let handle = self.handle.clone();
        window.on_add_local(move || {
            let handle = handle.clone();
            pick_folder("Add a local repository", None, move |path| {
                handle.add_local(path)
            });
        });
        let handle = self.handle.clone();
        let settings_context = context.clone();
        window.on_new_repository(move || {
            let handle = handle.clone();
            let start = settings_context
                .upgrade()
                .map(|context| context.settings().clone_root);
            pick_folder(
                "Choose a folder for the new repository",
                start.as_deref(),
                move |path| handle.create_repository(path),
            );
        });
        let handle = self.handle.clone();
        let open_context = context.clone();
        window.on_open_repository(with_window(&handle, move |handle, _, id: SharedString| {
            let Some(context) = open_context.upgrade() else {
                return;
            };
            open_repository(handle, &context, &id);
        }));
        let handle = self.handle.clone();
        window.on_toggle_pin(with_id(&handle, |handle, _, id| handle.toggle_pin(id)));
        let handle = self.handle.clone();
        window.on_open_folder(with_id(&handle, |handle, _, id| handle.open_folder(id)));
        let handle = self.handle.clone();
        window.on_remove_repository(with_id(&handle, |handle, _, id| handle.remove(id)));
        let handle = self.handle.clone();
        window.on_locate_repository(with_id(&handle, |handle, _, id| {
            let start = handle
                .path_of(id)
                .and_then(|path| path.parent().map(PathBuf::from));
            let handle = handle.clone();
            pick_folder("Locate the repository", start.as_deref(), move |path| {
                handle.locate(id, path)
            });
        }));
        let handle = self.handle.clone();
        window.on_save_group(move |id, group| {
            if let Some(id) = parse_id(&id) {
                handle.set_group(id, &group);
            }
        });
        let handle = self.handle.clone();
        let protocol_context = context.clone();
        window.on_clone_protocol_selected(move |ssh| {
            let (Some(window), Some(context)) =
                (handle.window.upgrade(), protocol_context.upgrade())
            else {
                return;
            };
            let protocol = if ssh { Protocol::Ssh } else { Protocol::Https };
            handle.set_clone_protocol(&window, protocol);
            if let Err(error) = context.update_settings(|settings| settings.clone_with_ssh = ssh) {
                tracing::warn!(%error, "could not save the clone protocol");
            }
        });
        let handle = self.handle.clone();
        window.on_show_clone(move |url| {
            let (Some(window), Some(context)) = (handle.window.upgrade(), context.upgrade()) else {
                return;
            };
            handle.show_clone(&window, &url, &context.settings().clone_root);
        });
        let handle = self.handle.clone();
        window.on_clone_url_edited(with_window(&handle, |handle, window, _: SharedString| {
            handle.update_clone_target(window);
        }));
        let handle = self.handle.clone();
        window.on_clone_destination_edited(with_window(
            &handle,
            |handle, window, _: SharedString| {
                handle.update_clone_target(window);
            },
        ));
        let handle = self.handle.clone();
        window.on_browse_clone_destination(move || {
            let Some(window) = handle.window.upgrade() else {
                return;
            };
            let current = PathBuf::from(window.get_clone_destination().as_str());
            let handle = handle.clone();
            pick_folder("Clone into folder", Some(&current), move |path| {
                if let Some(window) = handle.window.upgrade() {
                    window.set_clone_destination(SharedString::from(path.display().to_string()));
                    handle.update_clone_target(&window);
                }
            });
        });
        let handle = self.handle.clone();
        window.on_start_clone(move || {
            if let Some(window) = handle.window.upgrade() {
                handle.start_clone(&window);
            }
        });
        let handle = self.handle.clone();
        window.on_cancel_clone(move || {
            if let Some(window) = handle.window.upgrade() {
                handle.cancel_clone(&window);
            }
        });
    }

    fn wire_github(&self, context: Weak<AppContext>) {
        let window = &self.window;
        let handle = self.handle.clone();
        window.on_remote_query_changed(with_window(
            &handle,
            |handle, window, query: SharedString| {
                handle.set_remote_query(window, &query);
            },
        ));
        let handle = self.handle.clone();
        window.on_refresh_remote(move || {
            if let Some(window) = handle.window.upgrade() {
                handle.load_remote(&window);
            }
        });
        let handle = self.handle.clone();
        window.on_clone_remote(move |index| {
            let (Some(window), Some(context)) = (handle.window.upgrade(), context.upgrade()) else {
                return;
            };
            let url = usize::try_from(index).ok().and_then(|index| {
                handle
                    .state()
                    .remote
                    .get(index)
                    .map(|repository| repository.https_url.clone())
            });
            if let Some(url) = url {
                let settings = context.settings();
                let protocol = if settings.clone_with_ssh {
                    Protocol::Ssh
                } else {
                    Protocol::Https
                };
                handle.show_clone(&window, &url, &settings.clone_root);
                handle.set_clone_protocol(&window, protocol);
            }
        });
        let handle = self.handle.clone();
        window.on_show_sign_in(move || {
            if let Some(window) = handle.window.upgrade() {
                handle.show_sign_in(&window);
            }
        });
        let handle = self.handle.clone();
        window.on_sign_in(with_window(
            &handle,
            |handle, window, token: SharedString| {
                handle.sign_in(window, &token);
            },
        ));
        let handle = self.handle.clone();
        window.on_cancel_sign_in(move || {
            if let Some(window) = handle.window.upgrade() {
                handle.cancel_sign_in(&window);
            }
        });
        let handle = self.handle.clone();
        window.on_create_token(move || {
            if let Err(error) = open_address(NEW_TOKEN_PAGE) {
                handle.notify(
                    Tone::Danger,
                    "Could not open the browser",
                    &error.to_string(),
                );
            }
        });
        let handle = self.handle.clone();
        window.on_sign_out(move || handle.sign_out());
    }

    fn wire_settings(&self, context: Weak<AppContext>) {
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

    fn start_clock(&self) {
        let handle = self.handle.clone();
        self.clock
            .start(TimerMode::Repeated, CLOCK_INTERVAL, move || {
                if let Some(window) = handle.window.upgrade() {
                    handle.render_repositories(&window);
                    handle.render_remote(&window);
                    handle.refresh_all_details();
                }
            });
    }
}

impl WindowController for LauncherController {
    type Component = LauncherWindow;

    fn component(&self) -> &LauncherWindow {
        &self.window
    }

    fn apply_theme(&self, theme: ThemeChoice) {
        apply_theme(&self.window, theme);
    }
}

impl Drop for LauncherController {
    fn drop(&mut self) {
        self.handle.cancel_all();
    }
}

fn with_window<T: 'static>(
    handle: &LauncherHandle,
    action: impl Fn(&LauncherHandle, &LauncherWindow, T) + 'static,
) -> impl Fn(T) + 'static {
    let handle = handle.clone();
    move |value| {
        if let Some(window) = handle.window.upgrade() {
            action(&handle, &window, value);
        }
    }
}

fn with_id(
    handle: &LauncherHandle,
    action: impl Fn(&LauncherHandle, &LauncherWindow, Uuid) + 'static,
) -> impl Fn(SharedString) + 'static {
    with_window(handle, move |handle, window, id: SharedString| {
        if let Some(id) = parse_id(&id) {
            action(handle, window, id);
        }
    })
}

fn open_repository(handle: &LauncherHandle, context: &Rc<AppContext>, id: &str) {
    let Some(id) = parse_id(id) else {
        return;
    };
    let Some(path) = handle.path_of(id) else {
        return;
    };
    if let Err(error) = context.open_repository(&path) {
        tracing::error!(%error, path = %path.display(), "could not open the repository");
        handle.notify(
            Tone::Danger,
            "Could not open the repository",
            &error.to_string(),
        );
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
        clone_root: form.clone_root.to_string(),
        fetch_interval: form.fetch_interval.to_string(),
        diff_context: form.diff_context.to_string(),
        ignore_whitespace: form.ignore_whitespace,
        git_executable: form.git_executable.to_string(),
        confirm_destructive: form.confirm_destructive,
        check_for_updates: form.check_for_updates,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CloseDecision {
    Close,
    Wait,
    Confirm(&'static str),
}

fn close_decision(closing: bool, cloning: bool) -> CloseDecision {
    match (closing, cloning) {
        (true, true) => CloseDecision::Wait,
        (_, false) => CloseDecision::Close,
        (false, true) => CloseDecision::Confirm(
            "A clone is still running. Closing the launcher cancels it and removes the partly cloned folder first.",
        ),
    }
}

fn recovery_notice(recoveries: &[CorruptFile]) -> Option<String> {
    if recoveries.is_empty() {
        return None;
    }
    let files: Vec<String> = recoveries
        .iter()
        .map(|file| {
            let name = file
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| file.path.display().to_string());
            format!("{name} (backup: {})", file.backup.display())
        })
        .collect();
    Some(format!(
        "These files were damaged and replaced with defaults: {}.",
        files.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn notice_names_each_file_and_backup() {
        let notice = recovery_notice(&[CorruptFile {
            path: PathBuf::from("config").join("settings.json"),
            backup: PathBuf::from("config").join("settings.json.corrupt-1"),
        }])
        .unwrap();
        assert!(notice.contains("settings.json (backup: "));
        assert!(notice.contains("settings.json.corrupt-1"));
    }

    #[test]
    fn closing_during_a_clone_asks_then_waits_for_the_cleanup() {
        assert_eq!(close_decision(false, false), CloseDecision::Close);
        assert!(matches!(
            close_decision(false, true),
            CloseDecision::Confirm(message) if message.contains("clone")
        ));
        assert_eq!(close_decision(true, true), CloseDecision::Wait);
        assert_eq!(close_decision(true, false), CloseDecision::Close);
    }

    #[test]
    fn settings_view_round_trips() {
        let input = settings_input(&gitrooter_store::Settings::default());
        assert_eq!(input_from_view(&view_settings(&input)), input);
    }
}
