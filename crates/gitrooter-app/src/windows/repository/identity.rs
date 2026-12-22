use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::Identity;
use slint::ComponentHandle;

use crate::IdentityState;
use crate::windows::repository::handlers::handler0;
use crate::windows::repository::{RepositoryController, failure_notice};

const SAVE: &str = "Save name and email";

#[derive(Default)]
pub(super) struct IdentityQuestion {
    action: RefCell<String>,
}

impl RepositoryController {
    pub(super) fn bind_identity(self: &Rc<Self>) {
        let ui = self.workspace.window.global::<IdentityState>();
        let this = Rc::downgrade(self);
        ui.on_edited(handler0(&this, |controller| controller.identity_edited()));
        ui.on_accepted(handler0(&this, |controller| controller.save_identity()));
        ui.on_cancelled(handler0(&this, |controller| {
            controller.identity_cancelled()
        }));
    }

    pub(super) fn ask_identity(self: &Rc<Self>, action: &str) {
        action.clone_into(&mut self.identity.action.borrow_mut());
        let repository = Arc::clone(&self.workspace.repository);
        let weak = Rc::downgrade(self);
        self.workspace.spawn(
            move || repository.global_identity().unwrap_or_default(),
            move |identity| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };
                let ui = controller.workspace.window.global::<IdentityState>();
                ui.set_name(identity.name.into());
                ui.set_email(identity.email.into());
                ui.set_busy(false);
                controller.identity_edited();
                ui.set_shown(true);
            },
        );
    }

    fn identity_edited(&self) {
        let ui = self.workspace.window.global::<IdentityState>();
        ui.set_error("".into());
        ui.set_valid(is_complete(&self.entered_identity()));
    }

    fn entered_identity(&self) -> Identity {
        let ui = self.workspace.window.global::<IdentityState>();
        Identity {
            name: ui.get_name().trim().to_owned(),
            email: ui.get_email().trim().to_owned(),
        }
    }

    fn save_identity(self: &Rc<Self>) {
        let ui = self.workspace.window.global::<IdentityState>();
        let identity = self.entered_identity();
        if ui.get_busy() || !is_complete(&identity) {
            return;
        }
        ui.set_busy(true);
        self.run_git_action_filtered(
            SAVE,
            move |action| action.repository().save_global_identity(&identity),
            |_| false,
            move |controller, result| {
                let ui = controller.workspace.window.global::<IdentityState>();
                ui.set_busy(false);
                match result {
                    Ok(()) => {
                        ui.set_shown(false);
                        let action = controller.identity.action.borrow();
                        controller.workspace.toasts.success(
                            "Name and email saved",
                            &format!("Choose “{action}” again to finish."),
                        );
                    }
                    Err(error) => ui.set_error(failure_notice(SAVE, &error).message.into()),
                }
            },
        );
    }

    fn identity_cancelled(&self) {
        let ui = self.workspace.window.global::<IdentityState>();
        if ui.get_busy() {
            return;
        }
        ui.set_shown(false);
        let action = self.identity.action.borrow();
        self.workspace.toasts.info(
            &format!("{action} was not finished"),
            "Git needs your name and email to create commits.",
        );
    }
}

fn is_complete(identity: &Identity) -> bool {
    let is_forbidden =
        |character: char| character.is_whitespace() || matches!(character, '<' | '>');
    !identity.name.is_empty()
        && identity.email.contains('@')
        && !identity.email.contains(is_forbidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_and_a_plausible_email_are_needed() {
        let complete = |name: &str, email: &str| {
            is_complete(&Identity {
                name: name.to_owned(),
                email: email.to_owned(),
            })
        };
        assert!(complete("Dana Smith", "dana@example.com"));
        assert!(!complete("", "dana@example.com"));
        assert!(!complete("Dana Smith", ""));
        assert!(!complete("Dana Smith", "dana"));
        assert!(!complete("Dana Smith", "Dana <dana@example.com>"));
    }
}
