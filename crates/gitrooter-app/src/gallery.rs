use slint::ComponentHandle;

use crate::{GalleryWindow, Theme, ThemeMode};

pub fn run() -> anyhow::Result<()> {
    let windows = [open(ThemeMode::Dark)?, open(ThemeMode::Light)?];
    slint::run_event_loop()?;
    drop(windows);
    Ok(())
}

fn open(mode: ThemeMode) -> anyhow::Result<GalleryWindow> {
    let window = GalleryWindow::new()?;
    window.global::<Theme>().set_mode(mode);
    window.show()?;
    Ok(window)
}
