use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gitrooter_git::CancelFlag;
use slint::{Timer, TimerMode};
use tokio::sync::mpsc::unbounded_channel;

use crate::tasks::task_failure;
use crate::windows::repository::RepositoryController;
use crate::windows::repository::auto_fetch::{FetchFailures, fetch_interval, rescheduled};
use crate::windows::repository::git_action::failure_notice;
use crate::windows::repository::reload::ReloadKind;

#[derive(Default)]
pub(super) struct AutoFetch {
    failures: RefCell<FetchFailures>,
    timer: Timer,
    interval: Cell<Option<Duration>>,
    running: Cell<bool>,
}

impl RepositoryController {
    pub fn settings_changed(self: &Rc<Self>) {
        self.show_shortcuts();
        let minutes = self.workspace.settings().fetch_interval_minutes;
        if let Some(interval) = rescheduled(self.auto_fetch.interval.get(), minutes) {
            self.start_auto_fetch_timer(interval);
        }
    }

    pub(super) fn schedule_auto_fetch(self: &Rc<Self>) {
        self.start_auto_fetch_timer(fetch_interval(
            self.workspace.settings().fetch_interval_minutes,
        ));
    }

    fn start_auto_fetch_timer(self: &Rc<Self>, interval: Option<Duration>) {
        self.auto_fetch.interval.set(interval);
        let Some(interval) = interval else {
            self.auto_fetch.timer.stop();
            return;
        };
        let weak = Rc::downgrade(self);
        self.auto_fetch
            .timer
            .start(TimerMode::Repeated, interval, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.auto_fetch();
                }
            });
    }

    fn network_action_running(&self) -> bool {
        self.auto_fetch.running.get()
            || self.workspace.window.get_fetch_running()
            || self.workspace.window.get_pull_running()
            || self.workspace.window.get_push_running()
    }

    fn auto_fetch(self: &Rc<Self>) {
        let has_remotes = self
            .workspace
            .snapshot()
            .remotes
            .as_ref()
            .is_some_and(|remotes| !remotes.is_empty());
        if self.network_action_running() || !has_remotes {
            return;
        }
        self.auto_fetch.running.set(true);
        let (sender, _) = unbounded_channel();
        let silent = self.workspace.repository.without_prompts();
        let action = self
            .workspace
            .git_action_context(&silent, CancelFlag::new(), sender);
        let weak = Rc::downgrade(self);
        self.workspace.spawn_result(
            move || {
                let _guard = action.try_network_guard()?;
                Some(
                    action
                        .repository()
                        .fetch(None, false, action.credential(), |_| {}),
                )
            },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };
                controller.auto_fetch.running.set(false);
                let result = match result {
                    Ok(None | Some(Err(gitrooter_git::Error::Cancelled))) => return,
                    Ok(Some(result)) => result,
                    Err(error) => Err(task_failure(&error)),
                };
                if let Err(error) = &result {
                    tracing::warn!(%error, "automatic fetch failed");
                }
                let notify = controller
                    .auto_fetch
                    .failures
                    .borrow_mut()
                    .record(result.is_ok());
                if let (true, Err(error)) = (notify, &result) {
                    let notice = failure_notice("Automatic fetch", error);
                    controller.workspace.toasts.error(
                        "Automatic fetch failed twice",
                        &notice.message,
                        &notice.details,
                    );
                }
                controller.reload(ReloadKind::Branches);
            },
        );
    }
}
