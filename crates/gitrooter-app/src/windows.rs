pub mod launcher;
pub mod repository;
mod runnable;
pub mod ssh_prompt;
mod system_open;
pub mod toasts;

use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;

use crate::theme::ThemeChoice;

pub trait WindowController {
    type Component: ComponentHandle + 'static;

    fn component(&self) -> &Self::Component;

    fn apply_theme(&self, theme: ThemeChoice);

    fn window(&self) -> &slint::Window {
        self.component().window()
    }
}

pub fn focus_window(window: &slint::Window) -> anyhow::Result<()> {
    window.set_minimized(false);
    window.show()?;
    window.with_winit_window(|window| window.focus_window());
    Ok(())
}
