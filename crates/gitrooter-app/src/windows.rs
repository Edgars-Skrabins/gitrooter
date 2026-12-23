mod file_picker;
pub mod launcher;
pub mod repository;
mod runnable;
mod settings;
pub mod ssh_prompt;
mod system_open;
pub mod toasts;

use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;
use uuid::Uuid;

use crate::accounts::Accounts;
use crate::theme::ThemeChoice;
use crate::windows::settings::show_accounts;
use crate::{SettingsState, UpdateStatus};

pub trait WindowController {
    type Component: ComponentHandle + 'static;

    fn component(&self) -> &Self::Component;

    fn settings_state(&self) -> SettingsState<'_>;

    fn apply_theme(&self, theme: ThemeChoice);

    fn show_update(&self, update: UpdateStatus) {
        self.settings_state().set_update(update);
    }

    fn settings_shown(&self) -> bool {
        let state = self.settings_state();
        state.get_open() || state.get_account_open()
    }

    fn show_accounts(&self, accounts: &Accounts) {
        show_accounts(&self.settings_state(), accounts, self.account());
    }

    fn account(&self) -> Option<Uuid> {
        None
    }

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
