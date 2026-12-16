use std::rc::Rc;

use gitrooter_store::RepositoryEntry;

use crate::app_context::AppContext;
use crate::theme::apply_theme;
use crate::windows::WindowController;
use crate::{RepositoryWindow, ThemeMode};

pub struct RepositoryController {
    window: RepositoryWindow,
}

impl RepositoryController {
    pub fn new(context: &Rc<AppContext>, entry: RepositoryEntry) -> anyhow::Result<Rc<Self>> {
        let window = RepositoryWindow::new()?;
        apply_theme(&window, context.theme_mode());
        window.set_repository_name(entry.display_name.into());
        window.set_repository_path(entry.path.display().to_string().into());
        Ok(Rc::new(Self { window }))
    }
}

impl WindowController for RepositoryController {
    type Component = RepositoryWindow;

    fn component(&self) -> &RepositoryWindow {
        &self.window
    }

    fn apply_theme(&self, mode: ThemeMode) {
        apply_theme(&self.window, mode);
    }
}
