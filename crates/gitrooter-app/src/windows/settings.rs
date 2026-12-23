mod dialog;
mod form;
mod updating;

use std::rc::{Rc, Weak};

use slint::{ComponentHandle, Global, SharedString};

use crate::windows::toasts::Toasts;
use crate::{AppContext, SettingsState};

struct SettingsHandle<C: ComponentHandle> {
    window: slint::Weak<C>,
    context: Weak<AppContext>,
    toasts: Rc<Toasts>,
}

impl<C: ComponentHandle> Clone for SettingsHandle<C> {
    fn clone(&self) -> Self {
        Self {
            window: self.window.clone(),
            context: self.context.clone(),
            toasts: Rc::clone(&self.toasts),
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
    };
    let state = window.global::<SettingsState>();
    state.set_version(SharedString::from(env!("CARGO_PKG_VERSION")));
    state.set_update(context.update_view());
    dialog::wire(&state, &handle);
    updating::wire(&state, &handle);
}
