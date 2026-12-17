mod initials;
mod local_repository;
mod path_display;
mod relative_time;
mod remote_rows;
mod repository_rows;
mod settings_form;
mod system_open;

use std::rc::Rc;

use crate::app_context::AppContext;
use crate::theme::apply_theme;
use crate::windows::WindowController;
use crate::{LauncherWindow, ThemeMode};

pub struct LauncherController {
    window: LauncherWindow,
}

impl LauncherController {
    pub fn new(context: &Rc<AppContext>) -> anyhow::Result<Rc<Self>> {
        let window = LauncherWindow::new()?;
        apply_theme(&window, context.theme_mode());
        Ok(Rc::new(Self { window }))
    }
}

impl WindowController for LauncherController {
    type Component = LauncherWindow;

    fn component(&self) -> &LauncherWindow {
        &self.window
    }

    fn apply_theme(&self, mode: ThemeMode) {
        apply_theme(&self.window, mode);
    }
}
