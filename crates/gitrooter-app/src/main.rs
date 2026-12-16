mod gallery;

slint::include_modules!();

fn main() -> anyhow::Result<()> {
    if std::env::args().any(|arg| arg == "--gallery") {
        return gallery::run();
    }
    let window = AppWindow::new()?;
    window.run()?;
    Ok(())
}
