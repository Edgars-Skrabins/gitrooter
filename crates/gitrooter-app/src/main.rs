use std::process::ExitCode;

use gitrooter_app::{AppWindow, gallery};
use slint::ComponentHandle;

fn main() -> anyhow::Result<ExitCode> {
    if gitrooter_git::is_askpass_invocation() {
        return Ok(gitrooter_git::run_askpass(std::env::args_os().skip(1)));
    }
    if std::env::args().any(|arg| arg == "--gallery") {
        gallery::run()?;
        return Ok(ExitCode::SUCCESS);
    }
    let window = AppWindow::new()?;
    window.run()?;
    Ok(ExitCode::SUCCESS)
}
