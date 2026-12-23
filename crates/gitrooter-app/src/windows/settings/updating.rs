use std::rc::Rc;

use slint::{ComponentHandle, Global};

use super::SettingsHandle;
use crate::windows::system_open::open_address;
use crate::{SettingsState, Tone};

pub fn wire<C>(state: &SettingsState, handle: &SettingsHandle<C>)
where
    C: ComponentHandle + 'static,
    for<'a> SettingsState<'a>: Global<'a, C>,
{
    state.on_check_for_updates(handle.handler(|_, context| context.check_for_updates()));
    state.on_show_update(handle.handler(|state, context| {
        if state.get_open() {
            state.invoke_cancelled();
        }
        state.set_update(context.update_view());
        state.set_update_open(true);
    }));
    state.on_install_update(handle.handler(|_, context| context.install_update()));
    state.on_cancel_update(handle.handler(|state, context| {
        context.cancel_update();
        state.set_update_open(false);
    }));
    let toasts = Rc::clone(&handle.toasts);
    state.on_show_update_page(handle.handler(move |_, context| {
        let Some(page) = context.update_page() else {
            return;
        };
        if let Err(error) = open_address(&page) {
            toasts.notify(
                Tone::Danger,
                "Could not open the browser",
                &error.to_string(),
            );
        }
    }));
}
