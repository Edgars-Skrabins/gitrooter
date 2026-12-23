mod clone_events;
mod cloning;
mod github;
mod github_events;
mod launcher_handle;
mod local_repository;
mod path_display;
mod remote_rows;
mod repositories;
mod repository_events;
mod repository_rows;
mod trust;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gitrooter_store::CorruptFile;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, SharedString, Timer, TimerMode};

use self::launcher_handle::{LauncherHandle, LauncherState};
use crate::app_context::AppContext;
use crate::code_fonts::register_code_fonts;
use crate::theme::{ThemeChoice, apply_theme};
use crate::windows::WindowController;
use crate::windows::settings::wire_settings;
use crate::windows::toasts::Toasts;
use crate::{LauncherWindow, SettingsState, Tone};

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
        register_code_fonts(window.window());
        apply_theme(&window, context.theme());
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
            accounts: Arc::clone(context.accounts()),
            context: Rc::downgrade(context),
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
        controller.wire_cloning(Rc::downgrade(context));
        controller.wire_github(Rc::downgrade(context));
        wire_settings(&controller.window, context, &controller.handle.toasts);
        controller.wire_trust(Rc::downgrade(context));
        controller.wire_closing();
        controller.start_clock();
        controller.handle.reload_repositories(&controller.window);
        controller.accounts_changed();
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

    pub fn accounts_changed(&self) {
        self.handle.show_account(&self.window);
    }

    pub fn is_busy(&self) -> bool {
        self.window.get_clone_running() || self.settings_state().get_account_busy()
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

    fn settings_state(&self) -> SettingsState<'_> {
        self.window.global()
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
            let backup = file.backup.display();
            match &file.unreadable {
                Some(fields) => format!(
                    "{name}: could not read all of {}. The rest was kept (backup: {backup}).",
                    fields.join(", ")
                ),
                None => format!("{name}: damaged and replaced with defaults (backup: {backup})."),
            }
        })
        .collect();
    Some(files.join("\n"))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn notice_names_each_file_and_backup() {
        let file = |unreadable| CorruptFile {
            path: PathBuf::from("config").join("settings.json"),
            backup: PathBuf::from("config").join("settings.json.corrupt-1"),
            unreadable,
        };
        let notice = recovery_notice(&[file(None)]).unwrap();
        assert!(notice.contains("settings.json: damaged"));
        assert!(notice.contains("settings.json.corrupt-1"));
        let fields = vec!["theme".to_owned(), "palette".to_owned()];
        let notice = recovery_notice(&[file(Some(fields))]).unwrap();
        assert!(notice.contains("theme, palette"));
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
}
