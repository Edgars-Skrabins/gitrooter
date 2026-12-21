#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use gitrooter_app::{AppContext, gallery, launch_arguments, logging};
use gitrooter_store::StorePaths;

const RUNTIME_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(8);

fn main() -> anyhow::Result<ExitCode> {
    if gitrooter_git::is_askpass_invocation() {
        return Ok(gitrooter_git::run_askpass(
            std::env::args_os().skip(1),
            gitrooter_app::windows::ssh_prompt::ask,
        ));
    }
    if std::env::args().any(|arg| arg == "--gallery") {
        gallery::run()?;
        return Ok(ExitCode::SUCCESS);
    }
    let paths = match StorePaths::locate() {
        Ok(paths) => paths,
        Err(error) => return Ok(startup_failed(&error.into())),
    };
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
    let repository = launch_arguments::repository_argument(std::env::args_os().skip(1));
    open_initial_window(&context, repository.as_deref())?;
    slint::run_event_loop_until_quit()?;
    context.shutdown();
    drop(context);
    runtime.shutdown_timeout(RUNTIME_SHUTDOWN_TIMEOUT);
    Ok(ExitCode::SUCCESS)
}

fn open_initial_window(context: &Rc<AppContext>, repository: Option<&Path>) -> anyhow::Result<()> {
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
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("GitRooter could not start")
        .set_description(startup_message(error))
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
