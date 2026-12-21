use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use gitrooter_git::CommitId;
use slint::{Model, ModelRc, Timer, VecModel};

use crate::{ToastItem, Tone};

const DISMISS_AFTER: Duration = Duration::from_secs(5);
const MAX_TOASTS: usize = 4;
const SIGN_IN_TEXT: &str = "Sign in to GitHub";
const SHOW_WORKTREE_TEXT: &str = "Show worktree";
const SHOW_STASH_TEXT: &str = "Show stash";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastAction {
    SignIn,
    ShowWorktree(PathBuf),
    ShowStash(CommitId),
}

impl ToastAction {
    fn text(&self) -> &'static str {
        match self {
            ToastAction::SignIn => SIGN_IN_TEXT,
            ToastAction::ShowWorktree(_) => SHOW_WORKTREE_TEXT,
            ToastAction::ShowStash(_) => SHOW_STASH_TEXT,
        }
    }
}

pub struct Toasts {
    model: Rc<VecModel<ToastItem>>,
    actions: RefCell<HashMap<i32, ToastAction>>,
    next_id: Cell<i32>,
    weak: Weak<Toasts>,
}

impl Toasts {
    pub fn new() -> Rc<Toasts> {
        Rc::new_cyclic(|weak| Toasts {
            model: Rc::new(VecModel::default()),
            actions: RefCell::new(HashMap::new()),
            next_id: Cell::new(0),
            weak: weak.clone(),
        })
    }

    pub fn model(&self) -> ModelRc<ToastItem> {
        ModelRc::from(Rc::clone(&self.model))
    }

    pub fn success(&self, title: &str, message: &str) {
        self.show(Tone::Success, title, message, "", None);
    }

    pub fn info(&self, title: &str, message: &str) {
        self.show(Tone::Info, title, message, "", None);
    }

    pub fn info_with_action(&self, title: &str, message: &str, action: ToastAction) {
        self.show(Tone::Info, title, message, "", Some(action));
    }

    pub fn warning(&self, title: &str, message: &str, details: &str) {
        self.show(Tone::Warning, title, message, details, None);
    }

    pub fn error(&self, title: &str, message: &str, details: &str) {
        self.show(Tone::Danger, title, message, details, None);
    }

    pub fn error_with_action(
        &self,
        title: &str,
        message: &str,
        details: &str,
        action: ToastAction,
    ) {
        self.show(Tone::Danger, title, message, details, Some(action));
    }

    pub fn dismiss(&self, id: i32) {
        self.actions.borrow_mut().remove(&id);
        if let Some(index) = self.model.iter().position(|toast| toast.id == id) {
            self.model.remove(index);
        }
    }

    pub fn action(&self, id: i32) -> Option<ToastAction> {
        let action = self.actions.borrow().get(&id).cloned();
        self.dismiss(id);
        action
    }

    fn show(
        &self,
        tone: Tone,
        title: &str,
        message: &str,
        details: &str,
        action: Option<ToastAction>,
    ) {
        let id = self.next_id.get();
        self.next_id.set(id.wrapping_add(1));
        while self.model.row_count() >= MAX_TOASTS {
            if let Some(oldest) = self.model.row_data(0) {
                self.dismiss(oldest.id);
            }
        }
        let action_text = action.as_ref().map(ToastAction::text).unwrap_or_default();
        if let Some(action) = action {
            self.actions.borrow_mut().insert(id, action);
        }
        self.model.push(ToastItem {
            id,
            tone,
            title: title.into(),
            message: message.into(),
            details: details.into(),
            action_text: action_text.into(),
        });
        if tone != Tone::Danger {
            let weak = self.weak.clone();
            Timer::single_shot(DISMISS_AFTER, move || {
                if let Some(toasts) = weak.upgrade() {
                    toasts.dismiss(id);
                }
            });
        }
    }
}
