use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use gitrooter_git::{CommitId, Diff, Error, Stash};
use slint::ComponentHandle;

use crate::relative_time::{now_seconds, relative_time, relative_time_short};
use crate::requests::{Request, Requests};
use crate::windows::WindowController;
use crate::windows::repository::diff_panes::{DiffEvent, DiffPane};
use crate::windows::repository::sidebar::stash_id;
use crate::windows::repository::sidebar_menu::MenuItem;
use crate::windows::repository::{Confirmation, ReloadKind, RepositoryController, RepositoryView};
use crate::{RepositoryDialog, StashViewState, WorkspaceTab};

const NO_FILES: &[&str] = &[];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StashAction {
    Push,
    Apply,
    Pop,
    Drop,
    Branch,
}

impl StashAction {
    const ALL: [StashAction; 5] = [
        StashAction::Push,
        StashAction::Apply,
        StashAction::Pop,
        StashAction::Drop,
        StashAction::Branch,
    ];

    pub fn id(self) -> &'static str {
        match self {
            StashAction::Push => "stash.push",
            StashAction::Apply => "stash.apply",
            StashAction::Pop => "stash.pop",
            StashAction::Drop => "stash.drop",
            StashAction::Branch => "stash.branch",
        }
    }

    pub fn parse(id: &str) -> Option<StashAction> {
        StashAction::ALL
            .into_iter()
            .find(|action| action.id() == id)
    }
}

pub fn stash_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::action(StashAction::Apply.id(), "Apply"),
        MenuItem::action(StashAction::Pop.id(), "Pop"),
        MenuItem::action(StashAction::Branch.id(), "Create branch from stash…"),
        MenuItem::Separator,
        MenuItem::danger(StashAction::Drop.id(), "Drop…"),
    ]
}

pub fn stashes_header_menu() -> Vec<MenuItem> {
    vec![MenuItem::action(StashAction::Push.id(), "Stash changes…")]
}

pub fn stash_name(index: usize) -> String {
    format!("stash@{{{index}}}")
}

pub fn stash_detail(stash: &Stash, now: i64) -> String {
    let age = relative_time_short(now, stash.time.seconds);
    match &stash.branch {
        Some(branch) => format!("{branch} · {age}"),
        None => age,
    }
}

pub fn stash_title(stash: &Stash) -> String {
    if stash.message.trim().is_empty() {
        stash_name(stash.index)
    } else {
        stash.message.clone()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashRef {
    pub index: usize,
    pub id: CommitId,
}

impl StashRef {
    pub fn of(stash: &Stash) -> StashRef {
        StashRef {
            index: stash.index,
            id: stash.id.clone(),
        }
    }

    fn name(&self) -> String {
        stash_name(self.index)
    }
}

pub fn follow(shown: &StashRef, stashes: &[Stash]) -> Option<StashRef> {
    stashes
        .iter()
        .find(|stash| stash.id == shown.id)
        .map(StashRef::of)
}

pub struct StashesView {
    controller: Weak<RepositoryController>,
    diff: Rc<DiffPane>,
    shown: RefCell<Option<StashRef>>,
    branching: RefCell<Option<StashRef>>,
    diff_requests: Requests,
}

impl StashesView {
    pub fn new(controller: Weak<RepositoryController>, diff: Rc<DiffPane>) -> StashesView {
        StashesView {
            controller,
            diff,
            shown: RefCell::new(None),
            branching: RefCell::new(None),
            diff_requests: Requests::default(),
        }
    }

    fn ui(&self, apply: impl FnOnce(&StashViewState)) {
        if let Some(controller) = self.controller.upgrade() {
            apply(&controller.component().global::<StashViewState>());
        }
    }

    pub fn shown(&self) -> Option<StashRef> {
        self.shown.borrow().clone()
    }

    fn show(&self, stash: &Stash) {
        let reference = StashRef::of(stash);
        let same = self
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|shown| shown.id == reference.id);
        *self.shown.borrow_mut() = Some(reference.clone());
        self.show_header(stash);
        if same {
            return;
        }
        self.diff.clear();
        self.diff.set_loading(true);
        self.diff.scroll_to(0.0, 0.0);
        self.ui(|ui| ui.set_diff_error("".into()));
        self.load(reference.id);
    }

    fn show_header(&self, stash: &Stash) {
        let now = now_seconds();
        self.ui(|ui| {
            ui.set_name(stash_name(stash.index).into());
            ui.set_message(stash_title(stash).into());
            ui.set_branch(stash.branch.clone().unwrap_or_default().into());
            ui.set_time(relative_time(now, stash.time.seconds).into());
            ui.set_short_id(stash.id.short().into());
        });
    }

    fn clear(&self) {
        *self.shown.borrow_mut() = None;
        self.diff_requests.outdate();
        self.diff.clear();
    }

    fn load(&self, id: CommitId) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let request = self.diff_requests.start();
        let repository = Arc::clone(controller.repository());
        let weak = Rc::downgrade(&controller);
        controller.spawn(
            move || repository.stash_diff(&id),
            move |result| {
                if let Some(controller) = weak.upgrade() {
                    controller.stashes.loaded(&request, result);
                }
            },
        );
    }

    fn loaded(&self, request: &Request, result: gitrooter_git::Result<Diff>) {
        if !request.is_latest() {
            return;
        }
        match result {
            Ok(diff) => {
                self.diff.show(diff);
                self.ui(|ui| ui.set_diff_error("".into()));
            }
            Err(error) => {
                tracing::warn!(%error, "could not load the stash diff");
                self.diff.clear();
                self.diff.set_loading(false);
                self.ui(|ui| ui.set_diff_error(error.to_string().into()));
            }
        }
    }

    fn stashes_reloaded(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let Some(shown) = self.shown() else {
            return;
        };
        let followed = {
            let snapshot = controller.snapshot();
            let stashes = snapshot.stashes.as_deref().unwrap_or_default();
            follow(&shown, stashes).and_then(|reference| stashes.get(reference.index).cloned())
        };
        match followed {
            Some(stash) => {
                *self.shown.borrow_mut() = Some(StashRef::of(&stash));
                self.show_header(&stash);
                controller
                    .window
                    .set_sidebar_selected_id(stash_id(stash.index).into());
            }
            None => controller.leave_stash(),
        }
    }

    fn bind(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let ui = controller.component().global::<StashViewState>();
        let weak = Rc::downgrade(&controller);
        ui.on_action(move |id| {
            if let (Some(controller), Some(action)) = (weak.upgrade(), StashAction::parse(&id)) {
                let shown = controller.stashes.shown();
                controller.stash_command(shown, action);
            }
        });
        let weak = Rc::downgrade(&controller);
        ui.on_create_branch(move |name| {
            if let Some(controller) = weak.upgrade() {
                controller.create_stash_branch(name.trim().to_owned());
            }
        });
    }
}

impl RepositoryView for StashesView {
    fn start(&self) {
        self.bind();
    }

    fn on_reloaded(&self, kind: ReloadKind) {
        if kind == ReloadKind::Stashes {
            self.stashes_reloaded();
        }
    }

    fn on_diff(&self, event: DiffEvent) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let work_dir = controller.work_dir();
        match event {
            DiffEvent::OpenFile(file) => {
                controller.open_diff_file(&work_dir, self.diff.file_path(file));
            }
            DiffEvent::ShowHistory(file) => {
                controller.show_diff_file_history(&work_dir, None, self.diff.file_path(file));
            }
            _ => {}
        }
    }
}

impl RepositoryController {
    pub(super) fn show_stash(self: &Rc<Self>, index: usize) {
        let stash = self
            .snapshot()
            .stashes
            .as_deref()
            .and_then(|stashes| stashes.get(index).cloned());
        let Some(stash) = stash else {
            return;
        };
        self.close_file();
        self.stashes.show(&stash);
        self.window.set_stash_shown(true);
        self.window
            .set_sidebar_selected_id(stash_id(stash.index).into());
    }

    pub(super) fn show_stash_by_id(self: &Rc<Self>, id: &CommitId) {
        let index = self
            .snapshot()
            .stashes
            .iter()
            .flatten()
            .find(|stash| stash.id == *id)
            .map(|stash| stash.index);
        match index {
            Some(index) => self.show_stash(index),
            None => self
                .toasts
                .info("Stash not found", "It was applied or dropped already."),
        }
    }

    pub(super) fn close_stash(&self) -> bool {
        if !self.window.get_stash_shown() {
            return false;
        }
        self.window.set_stash_shown(false);
        self.stashes.clear();
        true
    }

    fn leave_stash(self: &Rc<Self>) {
        if self.close_stash() {
            let tab = self.window.get_selected_tab();
            self.show_tab(tab);
            self.view(tab).on_shown();
        }
    }

    fn followed(&self, stash: StashRef) -> StashRef {
        let snapshot = self.snapshot();
        follow(&stash, snapshot.stashes.as_deref().unwrap_or_default()).unwrap_or(stash)
    }

    pub(super) fn stash_command(self: &Rc<Self>, stash: Option<StashRef>, action: StashAction) {
        if action == StashAction::Push {
            self.open_stash();
            return;
        }
        let Some(stash) = stash else {
            return;
        };
        match action {
            StashAction::Push => {}
            StashAction::Apply => self.apply_stash(stash),
            StashAction::Pop => self.pop_stash(stash),
            StashAction::Drop => self.drop_stash(stash),
            StashAction::Branch => self.open_stash_branch(stash),
        }
    }

    pub fn open_stash(self: &Rc<Self>) {
        let clean = self
            .snapshot()
            .status
            .as_ref()
            .is_some_and(|status| status.files.is_empty());
        if clean {
            self.toasts
                .info("Nothing to stash", "There are no local changes.");
            return;
        }
        self.open_dialog(RepositoryDialog::Stash);
    }

    pub fn stash(self: &Rc<Self>, message: String, include_untracked: bool, keep_index: bool) {
        if self.window.get_dialog_busy() {
            return;
        }
        self.window.set_dialog_busy(true);
        self.run_git_action_then(
            "Stash",
            move |action| {
                let message = (!message.is_empty()).then_some(message.as_str());
                action
                    .repository()
                    .stash_push(message, include_untracked, keep_index, NO_FILES)
                    .map(|_| ())
            },
            move |controller, result| {
                controller.window.set_dialog_busy(false);
                if result.is_ok() {
                    controller.close_dialog();
                    let message = if keep_index {
                        "Staged changes were kept in the working copy."
                    } else {
                        "The working copy is clean again."
                    };
                    controller.toasts.success("Changes stashed", message);
                }
            },
        );
    }

    fn run_stash_action(
        self: &Rc<Self>,
        label: &'static str,
        stash: StashRef,
        work: fn(&gitrooter_git::Repository, &StashRef) -> gitrooter_git::Result<()>,
        done: impl FnOnce(&Rc<Self>, &StashRef) + 'static,
    ) {
        let stash = self.followed(stash);
        self.set_stash_busy(true);
        let target = stash.clone();
        self.run_git_action_then(
            label,
            move |action| work(action.repository(), &target),
            move |controller, result| {
                controller.set_stash_busy(false);
                if result.is_ok() {
                    done(controller, &stash);
                }
            },
        );
    }

    fn apply_stash(self: &Rc<Self>, stash: StashRef) {
        self.run_stash_action(
            "Apply stash",
            stash,
            |repository, stash| repository.stash_apply(stash.index, &stash.id),
            |controller, stash| {
                controller.toasts.success(
                    "Stash applied",
                    &format!("{} was applied and kept.", stash.name()),
                );
            },
        );
    }

    fn pop_stash(self: &Rc<Self>, stash: StashRef) {
        self.run_stash_action(
            "Pop stash",
            stash,
            |repository, stash| repository.stash_pop(stash.index, &stash.id),
            |controller, stash| {
                controller.toasts.success(
                    "Stash popped",
                    &format!("{} was applied and dropped.", stash.name()),
                );
                if controller
                    .stashes
                    .shown()
                    .is_some_and(|shown| shown.id == stash.id)
                {
                    controller.select_tab(WorkspaceTab::Changes);
                }
            },
        );
    }

    fn drop_stash(self: &Rc<Self>, stash: StashRef) {
        let title = self
            .snapshot()
            .stashes
            .as_deref()
            .and_then(|stashes| stashes.iter().find(|candidate| candidate.id == stash.id))
            .map(stash_title)
            .unwrap_or_else(|| stash.name());
        let confirmation = Confirmation {
            title: format!("Drop {}?", stash.name()),
            message: format!(
                "“{title}” is deleted. Its changes cannot be recovered from GitRooter."
            ),
            confirm_text: "Drop stash".to_owned(),
            danger: true,
        };
        self.confirm(confirmation, move |controller| {
            controller.run_stash_action(
                "Drop stash",
                stash,
                |repository, stash| repository.stash_drop(stash.index, &stash.id),
                |controller, stash| {
                    controller
                        .toasts
                        .info("Stash dropped", &format!("{} was deleted.", stash.name()));
                },
            );
        });
    }

    fn open_stash_branch(self: &Rc<Self>, stash: StashRef) {
        self.component()
            .global::<StashViewState>()
            .set_branch_dialog_stash(stash.name().into());
        *self.stashes.branching.borrow_mut() = Some(stash);
        self.open_dialog(RepositoryDialog::StashBranch);
    }

    fn create_stash_branch(self: &Rc<Self>, name: String) {
        if name.is_empty() || self.window.get_dialog_busy() {
            return;
        }
        let Some(stash) = self.stashes.branching.borrow().clone() else {
            return;
        };
        let stash = self.followed(stash);
        self.window.set_dialog_busy(true);
        let created = name.clone();
        self.run_git_action_then(
            "Create branch from stash",
            move |action| {
                action
                    .repository()
                    .stash_branch(&name, stash.index, &stash.id)
            },
            move |controller, result| {
                controller.window.set_dialog_busy(false);
                if result.is_ok() {
                    controller.stashes.branching.borrow_mut().take();
                    controller.close_dialog();
                    controller.toasts.success(
                        "Branch created",
                        &format!("{created} is checked out with the stashed changes."),
                    );
                    controller.select_tab(WorkspaceTab::Changes);
                } else if matches!(result, Err(Error::StashBranchIncomplete { .. })) {
                    controller.stashes.branching.borrow_mut().take();
                    controller.close_dialog();
                    controller.select_tab(WorkspaceTab::Changes);
                }
            },
        );
    }

    fn set_stash_busy(&self, busy: bool) {
        self.component().global::<StashViewState>().set_busy(busy);
    }
}

#[cfg(test)]
mod tests {
    use gitrooter_git::Timestamp;

    use super::*;

    fn id(digit: char) -> CommitId {
        digit.to_string().repeat(40).parse().unwrap()
    }

    fn stash(index: usize, digit: char, branch: Option<&str>, seconds: i64) -> Stash {
        Stash {
            index,
            message: format!("work {digit}"),
            id: id(digit),
            branch: branch.map(str::to_owned),
            time: Timestamp {
                seconds,
                offset_seconds: 0,
            },
        }
    }

    #[test]
    fn sidebar_details_show_branch_and_age() {
        let now = 1_000_000;
        assert_eq!(
            stash_detail(&stash(0, 'a', Some("main"), now - 3 * 3600), now),
            "main · 3h"
        );
        assert_eq!(stash_detail(&stash(0, 'a', None, now - 120), now), "2m");
    }

    #[test]
    fn empty_messages_fall_back_to_the_stash_name() {
        let mut unnamed = stash(4, 'a', None, 0);
        unnamed.message = " ".to_owned();
        assert_eq!(stash_title(&unnamed), "stash@{4}");
        assert_eq!(stash_title(&stash(1, 'b', None, 0)), "work b");
    }

    #[test]
    fn shown_stashes_are_followed_by_id_when_others_are_added() {
        let shown = StashRef {
            index: 0,
            id: id('a'),
        };
        let moved = [stash(0, 'b', None, 0), stash(1, 'a', None, 0)];
        assert_eq!(
            follow(&shown, &moved),
            Some(StashRef {
                index: 1,
                id: id('a'),
            })
        );
        assert_eq!(follow(&shown, &[stash(0, 'c', None, 0)]), None);
    }
}
