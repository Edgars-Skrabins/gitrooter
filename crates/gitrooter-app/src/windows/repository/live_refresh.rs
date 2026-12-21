use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use gitrooter_watch::ChangeSet;
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, TimerMode};
use tokio::sync::mpsc::unbounded_channel;

use crate::windows::repository::RepositoryController;
use crate::windows::repository::background::receive_on_ui;
use crate::windows::repository::change_routing::reloads_for;
use crate::windows::repository::reload::ReloadKind;
use crate::windows::repository::watching::{Watching, canonical, watched_worktrees};

const FOCUS_POLL_INTERVAL: Duration = Duration::from_millis(400);
const WATCH_RETRY_INTERVAL: Duration = Duration::from_secs(30);

impl RepositoryController {
    pub(super) fn start_watching(self: &Rc<Self>) {
        let (sender, receiver) = unbounded_channel::<ChangeSet>();
        let weak = Rc::downgrade(self);
        receive_on_ui(receiver, move |changes| {
            if let Some(controller) = weak.upgrade() {
                controller.handle_changes(&changes);
            }
        });
        let common_dir = self.paths.common_dir.clone();
        let current = self
            .paths
            .work_dir
            .clone()
            .zip(Some(self.paths.git_dir.clone()));
        let watching = Arc::clone(&self.watching);
        let weak = Rc::downgrade(self);
        self.spawn(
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
        *self.work_dir.borrow_mut() = work_dir;
        if started {
            self.watch_failures.set(0);
            self.sync_watches();
            return;
        }
        let failures = self.watch_failures.get() + 1;
        self.watch_failures.set(failures);
        if failures == 1 {
            self.toasts.error(
                "Live refresh is off",
                "The repository folder could not be watched. Changes made outside GitRooter appear when the window is focused. GitRooter keeps trying to watch it.",
                "",
            );
        }
        let weak = Rc::downgrade(self);
        self.watch_retry
            .start(TimerMode::SingleShot, WATCH_RETRY_INTERVAL, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.start_watching();
                }
            });
    }

    pub(super) fn sync_watches(self: &Rc<Self>) {
        let Some(worktrees) = self.snapshot().worktrees.clone() else {
            return;
        };
        let common_dir = self.paths.common_dir.clone();
        let generation = self.watch_generations.next();
        let generations = self.watch_generations.clone();
        let watching = Arc::clone(&self.watching);
        let weak = Rc::downgrade(self);
        self.spawn(
            move || {
                let wanted = watched_worktrees(&worktrees, &common_dir);
                let mut watching = watching.lock().unwrap_or_else(PoisonError::into_inner);
                if !generations.is_current(generation) {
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
                    controller.window.set_watching_text(text.into());
                }
            },
        );
    }

    fn handle_changes(self: &Rc<Self>, changes: &ChangeSet) {
        let reloads = reloads_for(changes, self.work_dir.borrow().as_deref());
        self.reload_set(reloads);
        for view in self.views() {
            view.on_change(changes);
        }
    }

    pub(super) fn track_focus(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.focus_timer
            .start(TimerMode::Repeated, FOCUS_POLL_INTERVAL, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.poll_focus();
                }
            });
    }

    fn poll_focus(self: &Rc<Self>) {
        let focused = self
            .window
            .window()
            .with_winit_window(|window| window.has_focus())
            .unwrap_or(false);
        if focused && !self.focused.get() {
            self.reload(ReloadKind::Status);
            for view in self.views() {
                view.on_focus();
            }
        }
        self.focused.set(focused);
    }
}
