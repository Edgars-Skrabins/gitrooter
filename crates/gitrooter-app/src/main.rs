#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use gitrooter_app::{AppContext, gallery, launch_arguments, logging};
use gitrooter_git::Repository;
use gitrooter_store::StorePaths;

const RUNTIME_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

fn main() -> anyhow::Result<ExitCode> {
    if gitrooter_git::is_askpass_invocation() {
        return Ok(gitrooter_git::run_askpass(std::env::args_os().skip(1)));
    }
    if std::env::args().any(|arg| arg == "--gallery") {
        gallery::run()?;
        return Ok(ExitCode::SUCCESS);
    }
    let paths = StorePaths::locate()?;
    let _log_guard = logging::init(Some(&paths.log_dir()));
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting GitRooter");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("gitrooter-worker")
        .build()?;
    let context = AppContext::load(paths, runtime.handle().clone())?;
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
    let opened = Repository::open_with_cli(path, context.git().clone())
        .map_err(anyhow::Error::from)
        .and_then(|_| context.open_repository(path));
    if let Err(error) = opened {
        tracing::error!(%error, path = %path.display(), "could not open the repository");
        return context.open_launcher();
    }
    Ok(())
}
