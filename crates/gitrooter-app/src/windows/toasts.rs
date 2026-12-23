use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use gitrooter_git::CommitId;
use slint::{Model, ModelRc, Timer, VecModel};

use crate::windows::repository::PushTarget;
use crate::{ToastItem, Tone};

const DISMISS_AFTER: Duration = Duration::from_secs(8);
const DISMISS_WITH_ACTION_AFTER: Duration = Duration::from_secs(20);
const MAX_TOASTS: usize = 4;
const SHOW_ACCOUNTS_TEXT: &str = "Show accounts";
const SHOW_WORKTREE_TEXT: &str = "Show worktree";
const PULL_TEXT: &str = "Pull…";
const FORCE_PUSH_TEXT: &str = "Force push…";
const SHOW_STASH_TEXT: &str = "Show stash";
const UPDATE_TEXT: &str = "Update…";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastAction {
    ShowAccounts,
    ShowWorktree(PathBuf),
    ShowStash(CommitId),
    Pull,
    ForcePush { target: PushTarget, tags: bool },
    Update,
}

impl ToastAction {
    fn text(&self) -> &'static str {
        match self {
            ToastAction::ShowAccounts => SHOW_ACCOUNTS_TEXT,
            ToastAction::ShowWorktree(_) => SHOW_WORKTREE_TEXT,
            ToastAction::ShowStash(_) => SHOW_STASH_TEXT,
            ToastAction::Pull => PULL_TEXT,
            ToastAction::ForcePush { .. } => FORCE_PUSH_TEXT,
            ToastAction::Update => UPDATE_TEXT,
        }
    }
}

pub struct Toasts {
    model: Rc<VecModel<ToastItem>>,
    actions: RefCell<HashMap<i32, Vec<ToastAction>>>,
    reported: RefCell<HashMap<i32, String>>,
    next_id: Cell<i32>,
    weak: Weak<Toasts>,
}

impl Toasts {
    pub fn new() -> Rc<Toasts> {
        Rc::new_cyclic(|weak| Toasts {
            model: Rc::new(VecModel::default()),
            actions: RefCell::new(HashMap::new()),
            reported: RefCell::new(HashMap::new()),
            next_id: Cell::new(0),
            weak: weak.clone(),
        })
    }

    pub fn model(&self) -> ModelRc<ToastItem> {
        ModelRc::from(Rc::clone(&self.model))
    }

    pub fn success(&self, title: &str, message: &str) {
        self.show(Tone::Success, false, title, message, "", Vec::new());
    }

    pub fn info(&self, title: &str, message: &str) {
        self.show(Tone::Info, false, title, message, "", Vec::new());
    }

    pub fn info_with_action(&self, title: &str, message: &str, action: ToastAction) {
        self.show(Tone::Info, false, title, message, "", vec![action]);
    }

    pub fn new_version(&self, version: &str) {
        self.show(
            Tone::Info,
            true,
            &format!("GitRooter {version} is available"),
            "",
            "",
            vec![ToastAction::Update],
        );
    }

    pub fn notify(&self, tone: Tone, title: &str, message: &str) {
        let lasting = matches!(tone, Tone::Danger | Tone::Warning);
        self.show(tone, lasting, title, message, "", Vec::new());
    }

    pub fn warning(&self, title: &str, message: &str, details: &str) {
        self.show(Tone::Warning, true, title, message, details, Vec::new());
    }

    pub fn error(&self, title: &str, message: &str, details: &str) {
        self.show(Tone::Danger, true, title, message, details, Vec::new());
    }

    pub fn error_with_action(
        &self,
        title: &str,
        message: &str,
        details: &str,
        action: ToastAction,
    ) {
        self.show(Tone::Danger, true, title, message, details, vec![action]);
    }

    pub fn error_with_actions(&self, title: &str, message: &str, actions: Vec<ToastAction>) {
        self.show(Tone::Danger, true, title, message, "", actions);
    }

    pub fn mark_newest_as_report_of(&self, action: &str) {
        if let Some(newest) = self.model.iter().last() {
            self.reported
                .borrow_mut()
                .insert(newest.id, action.to_owned());
        }
    }

    pub fn dismiss_reports_of(&self, action: &str) {
        let outdated: Vec<i32> = self
            .reported
            .borrow()
            .iter()
            .filter(|(_, reported)| *reported == action)
            .map(|(id, _)| *id)
            .collect();
        for id in outdated {
            self.dismiss(id);
        }
    }

    pub fn dismiss(&self, id: i32) {
        self.actions.borrow_mut().remove(&id);
        self.reported.borrow_mut().remove(&id);
        if let Some(index) = self.model.iter().position(|toast| toast.id == id) {
            self.model.remove(index);
        }
    }

    pub fn action(&self, id: i32, index: usize) -> Option<ToastAction> {
        let action = self
            .actions
            .borrow()
            .get(&id)
            .and_then(|actions| actions.get(index).cloned());
        self.dismiss(id);
        action
    }

    fn show(
        &self,
        tone: Tone,
        lasting: bool,
        title: &str,
        message: &str,
        details: &str,
        actions: Vec<ToastAction>,
    ) {
        let id = self.next_id.get();
        self.next_id.set(id.wrapping_add(1));
        while self.model.row_count() >= MAX_TOASTS {
            if let Some(oldest) = self.model.row_data(0) {
                self.dismiss(oldest.id);
            }
        }
        let text = |index: usize| {
            actions
                .get(index)
                .map(ToastAction::text)
                .unwrap_or_default()
        };
        let dismiss_after = if actions.is_empty() {
            DISMISS_AFTER
        } else {
            DISMISS_WITH_ACTION_AFTER
        };
        let (action_text, alternative_text) = (text(0), text(1));
        if !actions.is_empty() {
            self.actions.borrow_mut().insert(id, actions);
        }
        self.model.push(ToastItem {
            id,
            tone,
            title: title.into(),
            message: message.into(),
            details: details.into(),
            action_text: action_text.into(),
            alternative_text: alternative_text.into(),
        });
        if !lasting {
            let weak = self.weak.clone();
            Timer::single_shot(dismiss_after, move || {
                if let Some(toasts) = weak.upgrade() {
                    toasts.dismiss(id);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_success_removes_only_its_own_failures() {
        let toasts = Toasts::new();
        toasts.error("Push failed", "rejected", "");
        toasts.mark_newest_as_report_of("Push");
        toasts.error("Fetch failed", "offline", "");
        toasts.mark_newest_as_report_of("Fetch");
        toasts.dismiss_reports_of("Push");
        let titles: Vec<String> = toasts
            .model
            .iter()
            .map(|toast| toast.title.to_string())
            .collect();
        assert_eq!(titles, ["Fetch failed"]);
    }

    #[test]
    fn a_toast_can_offer_two_actions() {
        let toasts = Toasts::new();
        let force = ToastAction::ForcePush {
            target: PushTarget {
                remote: "origin".to_owned(),
                branch: "main".to_owned(),
                set_upstream: false,
            },
            tags: false,
        };
        toasts.error_with_actions(
            "Push failed",
            "behind",
            vec![ToastAction::Pull, force.clone()],
        );
        let toast = toasts.model.row_data(0).unwrap();
        assert_eq!(toast.action_text, PULL_TEXT);
        assert_eq!(toast.alternative_text, FORCE_PUSH_TEXT);
        assert_eq!(toasts.action(toast.id, 1), Some(force));
        assert_eq!(toasts.model.row_count(), 0);
        assert_eq!(toasts.action(toast.id, 0), None);
    }
}
