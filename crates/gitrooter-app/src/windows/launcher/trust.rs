use std::rc::Weak;

use super::LauncherController;
use crate::app_context::{AppContext, UntrustedPrograms};
use crate::trust_question::{trust_message, trust_title};

impl LauncherController {
    pub(super) fn wire_trust(&self, context: Weak<AppContext>) {
        let handle = self.handle.clone();
        self.window.on_trust_confirmed(move || {
            let untrusted = handle.state().untrusted.take();
            if let (Some(context), Some(untrusted)) = (context.upgrade(), untrusted) {
                context.trust_and_open(untrusted);
            }
        });
    }

    pub fn ask_for_trust(&self, untrusted: UntrustedPrograms) {
        self.window
            .set_trust_title(trust_title(&untrusted.path).into());
        self.window
            .set_trust_message(trust_message(&untrusted.programs).into());
        self.handle.state().untrusted = Some(untrusted);
        self.window.set_trust_open(true);
    }
}
