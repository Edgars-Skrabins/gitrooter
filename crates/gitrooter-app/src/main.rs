use std::process::ExitCode;

slint::include_modules!();

fn main() -> anyhow::Result<ExitCode> {
    if gitrooter_git::is_askpass_invocation() {
        return Ok(gitrooter_git::run_askpass(std::env::args_os().skip(1)));
    }
    let window = AppWindow::new()?;
    window.run()?;
    Ok(ExitCode::SUCCESS)
}
