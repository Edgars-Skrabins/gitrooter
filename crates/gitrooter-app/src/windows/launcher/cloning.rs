use std::path::Path;

use gitrooter_git::{CancelFlag, Error, Progress, SubmoduleFailure};
use slint::platform::WindowEvent;
use slint::{ComponentHandle, SharedString};

use super::launcher_handle::LauncherHandle;
use super::path_display::notice_path;
use crate::github_address::{Protocol, protocol_of, with_protocol};
use crate::tasks::spawn_ui_future;
use crate::windows::repository::failure_notice;
use crate::{
    CloneError, CloneRequest, CloneService, CloneSource, ClonedRepository, LauncherWindow, Tone,
    unique_destination,
};

const PERCENT: f32 = 100.0;
const INVALID_URL: &str =
    "Enter the address of a Git repository, such as https://github.com/owner/repository.git.";

impl LauncherHandle {
    pub fn show_clone(&self, window: &LauncherWindow, url: &str, destination: &Path) {
        if window.get_clone_running() {
            window.set_clone_open(true);
            return;
        }
        {
            let mut state = self.state();
            state.clone_remote = state
                .remote
                .iter()
                .find(|repository| !url.is_empty() && repository.https_url == url)
                .cloned();
        }
        window.set_clone_url(SharedString::from(url));
        window.set_clone_destination(SharedString::from(destination.display().to_string()));
        window.set_clone_error(SharedString::new());
        window.set_clone_phase(SharedString::new());
        window.set_clone_progress(0.0);
        window.set_clone_progress_known(false);
        window.set_clone_open(true);
        self.update_clone_target(window);
    }

    pub fn set_clone_protocol(&self, window: &LauncherWindow, protocol: Protocol) {
        let url = with_protocol(window.get_clone_url().as_str(), protocol);
        window.set_clone_url(SharedString::from(url));
        self.update_clone_target(window);
    }

    pub fn update_clone_target(&self, window: &LauncherWindow) {
        let source = self.clone_source(window.get_clone_url().as_str());
        let destination = window.get_clone_destination();
        let destination = destination.trim();
        let valid = source.is_valid();
        window.set_clone_url_valid(valid);
        let protocol = protocol_of(window.get_clone_url().as_str());
        window.set_clone_protocol_known(protocol.is_some());
        window.set_clone_with_ssh(protocol == Some(Protocol::Ssh));
        let target = match source.folder_name().filter(|_| valid) {
            Some(name) if !destination.is_empty() => {
                unique_destination(Path::new(destination), &name)
                    .display()
                    .to_string()
            }
            _ => String::new(),
        };
        window.set_clone_target(SharedString::from(target));
    }

    pub fn start_clone(&self, window: &LauncherWindow) {
        if window.get_clone_running() {
            return;
        }
        let url = window.get_clone_url().trim().to_string();
        let destination = window.get_clone_destination().trim().to_string();
        let source = self.clone_source(&url);
        if !source.is_valid() {
            window.set_clone_error(SharedString::from(INVALID_URL));
            return;
        }
        if destination.is_empty() {
            window.set_clone_error(SharedString::from("Choose a folder to clone into."));
            return;
        }
        let cancel = CancelFlag::new();
        self.state().clone_cancel = Some(cancel.clone());
        window.set_clone_error(SharedString::new());
        window.set_clone_phase(SharedString::from("Connecting…"));
        window.set_clone_progress(0.0);
        window.set_clone_progress_known(false);
        window.set_clone_running(true);
        let service = CloneService::new(self.git.clone(), self.registry.clone());
        let github = self.github.clone();
        let progress_window = self.window.clone();
        let launcher = self.clone();
        spawn_ui_future(
            &self.runtime,
            self.window.clone(),
            async move {
                let (signed_in, unreadable) = match github.token() {
                    Ok(token) => (token.is_some(), None),
                    Err(error) => (false, Some(error.to_string())),
                };
                let request = CloneRequest {
                    source,
                    destination_root: destination.into(),
                    signed_in,
                };
                service
                    .clone_repository(request, cancel, move |progress| {
                        report_progress(&progress_window, progress)
                    })
                    .await
                    .map_err(|error| error.explained_by(unreadable))
            },
            move |window, result| launcher.clone_finished(&window, result),
        );
    }

    pub fn cancel_clone(&self, window: &LauncherWindow) {
        if window.get_clone_running() {
            if let Some(cancel) = self.state().clone_cancel.as_ref() {
                cancel.cancel();
            }
            window.set_clone_phase(SharedString::from("Cancelling…"));
            window.set_clone_progress_known(false);
            return;
        }
        window.set_clone_open(false);
        window.invoke_focus_content();
    }

    fn clone_source(&self, url: &str) -> CloneSource {
        let url = url.trim();
        match self.state().clone_remote.as_ref() {
            Some(remote) if remote.https_url == url => CloneSource::Remote(remote.clone()),
            _ => CloneSource::Url(url.to_string()),
        }
    }

    fn clone_finished(
        &self,
        window: &LauncherWindow,
        result: Result<ClonedRepository, CloneError>,
    ) {
        self.state().clone_cancel = None;
        window.set_clone_running(false);
        if self.state().closing {
            window.window().dispatch_event(WindowEvent::CloseRequested);
            return;
        }
        match result {
            Ok(ClonedRepository {
                entry,
                failed_submodules,
            }) => {
                window.set_clone_open(false);
                self.reload_repositories(window);
                if failed_submodules.is_empty() {
                    self.notify(
                        Tone::Success,
                        &format!("Cloned {}", entry.display_name),
                        &notice_path(&entry.path),
                    );
                } else {
                    tracing::warn!(?failed_submodules, "some submodules were not cloned");
                    self.notify(
                        Tone::Warning,
                        &format!("Cloned {} without all submodules", entry.display_name),
                        &submodule_message(&failed_submodules),
                    );
                }
                window.invoke_open_repository(SharedString::from(entry.id.to_string()));
            }
            Err(CloneError::Cancelled) => {
                window.set_clone_open(false);
                window.invoke_focus_content();
            }
            Err(error) => {
                tracing::warn!(%error, "clone failed");
                window.set_clone_error(SharedString::from(error.to_string()));
                self.update_clone_target(window);
            }
        }
    }
}

fn submodule_message(failures: &[SubmoduleFailure]) -> String {
    let reasons: Vec<String> = failures
        .iter()
        .map(|failure| format!("{}: {}", failure.path, submodule_reason(&failure.error)))
        .collect();
    format!(
        "{}\nEverything else was cloned. To try again, run “git submodule update --init --recursive” in the repository.",
        reasons.join("\n")
    )
}

fn submodule_reason(error: &Error) -> String {
    let fatal = match error {
        Error::GitFailed { stderr, .. } => {
            stderr.lines().find_map(|line| line.strip_prefix("fatal:"))
        }
        _ => None,
    };
    match fatal {
        Some(reason) => reason.trim().to_owned(),
        None => failure_notice("Clone", error).message,
    }
}

fn report_progress(window: &slint::Weak<LauncherWindow>, progress: Progress) {
    let phase = format!("{}… {}%", progress.phase, progress.percent);
    let fraction = f32::from(progress.percent) / PERCENT;
    let delivered = window.upgrade_in_event_loop(move |window| {
        if window.get_clone_running() {
            window.set_clone_phase(SharedString::from(phase));
            window.set_clone_progress(fraction);
            window.set_clone_progress_known(true);
        }
    });
    if let Err(error) = delivered {
        tracing::debug!(%error, "dropped clone progress");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn submodules_that_failed_are_listed_with_their_reasons() {
        let failure = |path: &str, error| SubmoduleFailure {
            path: path.to_owned(),
            error,
        };
        let message = submodule_message(&[
            failure(
                "libs/gone",
                Error::GitFailed {
                    args: vec!["submodule".to_owned()],
                    code: Some(1),
                    stderr: "Cloning into 'libs/gone'...\nfatal: repository not found\nfatal: clone failed".to_owned(),
                },
            ),
            failure("libs/private", Error::AuthenticationFailed),
        ]);
        let lines: Vec<&str> = message.lines().collect();
        assert_eq!(lines[0], "libs/gone: repository not found");
        assert!(lines[1].starts_with("libs/private: Authentication with the remote failed."));
        assert!(lines[2].contains("git submodule update --init --recursive"));
    }
}
