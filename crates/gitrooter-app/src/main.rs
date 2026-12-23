#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::rc::Rc;
use std::time::Duration;

use gitrooter_app::launch_arguments::{LaunchCommand, attached_arguments, launch_command};
use gitrooter_app::single_instance::{self, Instance, Start};
use gitrooter_app::tasks::receive_on_ui;
use gitrooter_app::{AppContext, gallery, logging};
use gitrooter_github::{KeyringTokenStore, TokenStore};
use gitrooter_store::StorePaths;
use tokio::sync::mpsc::unbounded_channel;

const RUNTIME_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(8);
const RUNNING_APP_PATIENCE: Duration = Duration::from_secs(12);
const NOT_ANSWERING: &str = "GitRooter is already running but does not answer. Close it, or end it in the task manager, and start it again.";

fn main() -> anyhow::Result<ExitCode> {
    if gitrooter_git::is_askpass_invocation() {
        return Ok(gitrooter_git::run_askpass(
            std::env::args_os().skip(1),
            saved_token,
            gitrooter_app::windows::ssh_prompt::ask,
        ));
    }
    match launch_command(std::env::args_os().skip(1)) {
        LaunchCommand::Gallery => {
            gallery::run()?;
            Ok(ExitCode::SUCCESS)
        }
        LaunchCommand::AddToPath => Ok(change_search_path(true)),
        LaunchCommand::RemoveFromPath => Ok(change_search_path(false)),
        LaunchCommand::Open {
            repository,
            attached,
        } => open(repository, attached),
    }
}

fn saved_token(account: &str) -> Option<String> {
    let token = KeyringTokenStore::new()
        .load(account.parse().ok()?)
        .ok()??;
    Some(token.expose().to_owned())
}

fn open(repository: Option<PathBuf>, attached: bool) -> anyhow::Result<ExitCode> {
    let paths = match StorePaths::locate() {
        Ok(paths) => paths,
        Err(error) => return Ok(startup_failed(&error.into())),
    };
    let instance = match single_instance::start(&paths, repository.clone(), RUNNING_APP_PATIENCE) {
        Ok(Start::First(instance)) => instance,
        Ok(Start::HandedOver) => return Ok(ExitCode::SUCCESS),
        Ok(Start::Unanswered) => return Ok(startup_failed(&anyhow::anyhow!(NOT_ANSWERING))),
        Err(error) => return Ok(startup_failed(&error.into())),
    };
    match repository {
        Some(repository) if !attached && !cfg!(debug_assertions) => {
            drop(instance);
            start_detached(repository)?;
            Ok(ExitCode::SUCCESS)
        }
        repository => run(paths, instance, repository.as_deref()),
    }
}

fn run(
    paths: StorePaths,
    instance: Instance,
    repository: Option<&Path>,
) -> anyhow::Result<ExitCode> {
    let _log_guard = logging::init(Some(&paths.log_dir()));
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting GitRooter");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("gitrooter-worker")
        .build()?;
    let context = match AppContext::load(paths, runtime.handle().clone()) {
        Ok(context) => context,
        Err(error) => return Ok(startup_failed(&error)),
    };
    open_window(&context, repository)?;
    let _lock = accept_requests(&context, instance);
    if !cfg!(debug_assertions) {
        context.schedule_update_checks();
    }
    slint::run_event_loop_until_quit()?;
    context.shutdown();
    let update = context.take_ready_update();
    drop(context);
    runtime.shutdown_timeout(RUNTIME_SHUTDOWN_TIMEOUT);
    if let Some(Err(error)) = update.map(|update| update.start()) {
        return Ok(update_failed(&error));
    }
    Ok(ExitCode::SUCCESS)
}

fn accept_requests(context: &Rc<AppContext>, instance: Instance) -> File {
    let (sender, receiver) = unbounded_channel();
    let context = Rc::downgrade(context);
    receive_on_ui(receiver, move |request: single_instance::OpenRequest| {
        let Some(context) = context.upgrade() else {
            return;
        };
        match open_window(&context, request.repository.as_deref()) {
            Ok(()) => request.accept(),
            Err(error) => tracing::error!(%error, "could not open a window"),
        }
    });
    instance.serve(sender)
}

fn start_detached(repository: PathBuf) -> io::Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(attached_arguments(repository))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn()?;
    Ok(())
}

#[cfg(windows)]
fn change_search_path(add: bool) -> ExitCode {
    use gitrooter_app::search_path;
    let changed = std::env::current_exe().and_then(|executable| {
        let folder = executable.parent().ok_or(io::ErrorKind::NotFound)?;
        if add {
            search_path::add(folder)
        } else {
            search_path::remove(folder)
        }
    });
    match changed {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

#[cfg(not(windows))]
fn change_search_path(_add: bool) -> ExitCode {
    ExitCode::FAILURE
}

fn open_window(context: &Rc<AppContext>, repository: Option<&Path>) -> anyhow::Result<()> {
    let Some(path) = repository else {
        return context.open_launcher();
    };
    if let Err(error) = context.open_repository(path) {
        context.report_open_failure(path, &error);
        return context.open_launcher();
    }
    Ok(())
}

fn startup_failed(error: &anyhow::Error) -> ExitCode {
    tracing::error!(%error, "GitRooter could not start");
    show_failure("GitRooter could not start", &startup_message(error))
}

fn update_failed(error: &io::Error) -> ExitCode {
    tracing::error!(%error, "GitRooter could not update itself");
    show_failure(
        "GitRooter could not be updated",
        &format!("{error}. You can still start the version you have."),
    )
}

fn show_failure(title: &str, message: &str) -> ExitCode {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(message)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
    ExitCode::FAILURE
}

fn startup_message(error: &anyhow::Error) -> String {
    match error.downcast_ref::<gitrooter_git::Error>() {
        Some(gitrooter_git::Error::GitNotFound) => {
            "Git was not found. Install Git 2.40 or newer and make sure it is on the PATH, then start GitRooter again.".to_owned()
        }
        Some(gitrooter_git::Error::UnsupportedGitVersion { version }) => format!(
            "Git {version} is too old. Install Git 2.40 or newer, then start GitRooter again."
        ),
        _ if error.to_string() == NOT_ANSWERING => NOT_ANSWERING.to_owned(),
        _ => format!("GitRooter could not load its settings or find Git: {error:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_git_gets_an_explanation() {
        let missing = anyhow::Error::from(gitrooter_git::Error::GitNotFound);
        assert!(startup_message(&missing).starts_with("Git was not found"));
        let old = anyhow::Error::from(gitrooter_git::Error::UnsupportedGitVersion {
            version: "2.30.0".to_owned(),
        });
        assert!(startup_message(&old).contains("2.30.0"));
        let other = anyhow::anyhow!("disk full");
        assert!(startup_message(&other).contains("disk full"));
    }
}
