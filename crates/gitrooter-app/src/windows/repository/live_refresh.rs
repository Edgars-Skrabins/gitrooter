use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gitrooter_watch::ChangeSet;
use slint::{Timer, TimerMode};
use tokio::sync::mpsc::unbounded_channel;

use crate::requests::Requests;
use crate::tasks::receive_on_ui;
use crate::windows::repository::RepositoryController;
use crate::windows::repository::change_routing::reloads_for;
use crate::windows::repository::reload::ReloadKind;
use crate::windows::repository::watching::{Watching, canonical, watched_worktrees};

const WATCH_RETRY_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct LiveRefresh {
    watching: Arc<Mutex<Option<Watching>>>,
    requests: Requests,
    failures: Cell<u32>,
    retry: Timer,
    work_dir: RefCell<Option<PathBuf>>,
    unfocused: Cell<bool>,
}

impl RepositoryController {
    pub(super) fn start_watching(self: &Rc<Self>) {
        let (sender, receiver) = unbounded_channel::<ChangeSet>();
        let weak = Rc::downgrade(self);
        receive_on_ui(receiver, move |changes| {
            if let Some(controller) = weak.upgrade() {
                controller.handle_changes(&changes);
            }
        });
        let common_dir = self.workspace.paths.common_dir.clone();
        let current = self
            .workspace
            .paths
            .work_dir
            .clone()
            .zip(Some(self.workspace.paths.git_dir.clone()));
        let watching = Arc::clone(&self.live.watching);
        let weak = Rc::downgrade(self);
        self.workspace.spawn(
            move || {
                let current =
                    current.map(|(work_dir, git_dir)| (canonical(&work_dir), canonical(&git_dir)));
                let work_dir = current.as_ref().map(|(work_dir, _)| work_dir.clone());
                let started = Watching::start(&common_dir, current, move |changes| {
                    let _ = sender.send(changes);
                });
                let started = match started {
                    Ok(started) => {
                        *watching.lock().unwrap_or_else(PoisonError::into_inner) = Some(started);
                        true
                    }
                    Err(error) => {
                        tracing::warn!(%error, "could not watch the repository");
                        false
                    }
                };
                (work_dir, started)
            },
            move |(work_dir, started)| {
                if let Some(controller) = weak.upgrade() {
                    controller.watching_started(work_dir, started);
                }
            },
        );
    }

    fn watching_started(self: &Rc<Self>, work_dir: Option<PathBuf>, started: bool) {
        *self.live.work_dir.borrow_mut() = work_dir;
        if started {
            self.live.failures.set(0);
            self.sync_watches();
            return;
        }
        let failures = self.live.failures.get() + 1;
        self.live.failures.set(failures);
        if failures == 1 {
            self.workspace.toasts.error(
                "Live refresh is off",
                "The repository folder could not be watched. Changes made outside GitRooter appear when the window is focused. GitRooter keeps trying to watch it.",
                "",
            );
        }
        let weak = Rc::downgrade(self);
        self.live
            .retry
            .start(TimerMode::SingleShot, WATCH_RETRY_INTERVAL, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.start_watching();
                }
            });
    }

    pub(super) fn sync_watches(self: &Rc<Self>) {
        let Some(worktrees) = self.workspace.snapshot().worktrees.clone() else {
            return;
        };
        let common_dir = self.workspace.paths.common_dir.clone();
        let request = self.live.requests.start();
        let watching = Arc::clone(&self.live.watching);
        let weak = Rc::downgrade(self);
        self.workspace.spawn(
            move || {
                let wanted = watched_worktrees(&worktrees, &common_dir);
                let mut watching = watching.lock().unwrap_or_else(PoisonError::into_inner);
                if !request.is_latest() {
                    return None;
                }
                watching.as_mut().map(|watching| watching.sync(&wanted))
            },
            move |watched| {
                if let (Some(controller), Some(watched)) = (weak.upgrade(), watched) {
                    let text = match watched {
                        1 => "Watching 1 worktree".to_owned(),
                        count => format!("Watching {count} worktrees"),
                    };
                    controller.workspace.window.set_watching_text(text.into());
                }
            },
        );
    }

    fn handle_changes(self: &Rc<Self>, changes: &ChangeSet) {
        let reloads = reloads_for(changes, self.live.work_dir.borrow().as_deref());
        self.reload_set(reloads);
        for view in self.views() {
            view.on_change(changes);
        }
    }

    pub fn focus_changed(self: &Rc<Self>, focused: bool) {
        if focused && self.live.unfocused.get() {
            self.reload(ReloadKind::Status);
            for view in self.views() {
                view.on_focus();
            }
        }
        self.live.unfocused.set(!focused);
    }
}
