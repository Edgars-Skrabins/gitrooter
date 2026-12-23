mod accounts;
mod dialog;
mod form;
mod updating;

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use gitrooter_git::CancelFlag;
use slint::{ComponentHandle, Global, SharedString};

pub use self::accounts::{detail as account_detail, show_accounts, shown_login};
pub use self::form::{MAX_DIFF_CONTEXT, MAX_FETCH_INTERVAL, parse_number};
use crate::windows::toasts::Toasts;
use crate::{AppContext, SettingsState};

struct SettingsHandle<C: ComponentHandle> {
    window: slint::Weak<C>,
    context: Weak<AppContext>,
    toasts: Rc<Toasts>,
    adding: Rc<RefCell<Option<CancelFlag>>>,
}

impl<C: ComponentHandle> Clone for SettingsHandle<C> {
    fn clone(&self) -> Self {
        Self {
            window: self.window.clone(),
            context: self.context.clone(),
            toasts: Rc::clone(&self.toasts),
            adding: Rc::clone(&self.adding),
        }
    }
}

impl<C> SettingsHandle<C>
where
    C: ComponentHandle + 'static,
    for<'a> SettingsState<'a>: Global<'a, C>,
{
    fn with(&self, action: impl FnOnce(&SettingsState, &Rc<AppContext>)) {
        if let (Some(window), Some(context)) = (self.window.upgrade(), self.context.upgrade()) {
            action(&window.global::<SettingsState>(), &context);
        }
    }

    fn handler(
        &self,
        action: impl Fn(&SettingsState, &Rc<AppContext>) + 'static,
    ) -> impl Fn() + 'static {
        let handle = self.clone();
        move || handle.with(&action)
    }
}

pub fn wire_settings<C>(window: &C, context: &Rc<AppContext>, toasts: &Rc<Toasts>)
where
    C: ComponentHandle + 'static,
    for<'a> SettingsState<'a>: Global<'a, C>,
{
    let handle = SettingsHandle {
        window: window.as_weak(),
        context: Rc::downgrade(context),
        toasts: Rc::clone(toasts),
        adding: Rc::default(),
    };
    let state = window.global::<SettingsState>();
    state.set_version(SharedString::from(env!("CARGO_PKG_VERSION")));
    state.set_update(context.update_view());
    show_accounts(&state, context.accounts(), None);
    accounts::wire(&state, &handle);
    dialog::wire(&state, &handle);
    updating::wire(&state, &handle);
}
