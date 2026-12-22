mod clone_events;
mod cloning;
mod file_picker;
mod github;
mod github_events;
mod launcher_handle;
mod local_repository;
mod path_display;
mod remote_rows;
mod repositories;
mod repository_events;
mod repository_rows;
mod settings_events;
mod settings_form;
mod trust;
mod updating;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gitrooter_store::CorruptFile;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, SharedString, Timer, TimerMode};

use self::launcher_handle::{LauncherHandle, LauncherState};
use crate::app_context::AppContext;
use crate::theme::{ThemeChoice, apply_theme};
use crate::windows::WindowController;
use crate::windows::toasts::Toasts;
use crate::{LauncherWindow, Tone};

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
        controller.wire_cloning(Rc::downgrade(context));
        controller.wire_github(Rc::downgrade(context));
        controller.wire_settings(Rc::downgrade(context));
        controller.wire_updates(Rc::downgrade(context));
        controller.wire_trust(Rc::downgrade(context));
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
}
