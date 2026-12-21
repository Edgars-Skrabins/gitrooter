use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::{CancelFlag, Progress, Repository};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::WorkspaceTab;
use crate::model_index::count;
use crate::tasks::{receive_on_ui, task_failure};
use crate::windows::repository::RepositoryController;
use crate::windows::repository::git_action::{GitActionContext, failure_notice};
use crate::windows::toasts::ToastAction;

pub(super) struct BackgroundTask {
    id: u64,
    label: String,
    progress: Option<Progress>,
    cancel: CancelFlag,
}

impl RepositoryController {
    pub fn run_git_action<T, W>(self: &Rc<Self>, label: impl Into<String>, work: W)
    where
        T: Send + 'static,
        W: FnOnce(&GitActionContext) -> gitrooter_git::Result<T> + Send + 'static,
    {
        self.run_git_action_then(label, work, |_, _| {});
    }

    pub fn run_git_action_then<T, W, F>(
        self: &Rc<Self>,
        label: impl Into<String>,
        work: W,
        finished: F,
    ) where
        T: Send + 'static,
        W: FnOnce(&GitActionContext) -> gitrooter_git::Result<T> + Send + 'static,
        F: FnOnce(&Rc<Self>, gitrooter_git::Result<T>) + 'static,
    {
        self.run_git_action_filtered(label, work, |_| true, finished);
    }

    pub fn run_git_action_filtered<T, W, R, F>(
        self: &Rc<Self>,
        label: impl Into<String>,
        work: W,
        reports: R,
        finished: F,
    ) where
        T: Send + 'static,
        W: FnOnce(&GitActionContext) -> gitrooter_git::Result<T> + Send + 'static,
        R: FnOnce(&gitrooter_git::Error) -> bool + 'static,
        F: FnOnce(&Rc<Self>, gitrooter_git::Result<T>) + 'static,
    {
        let label = label.into();
        let cancel = CancelFlag::new();
        let task = self.begin_task(&label, &cancel);
        let (sender, receiver) = unbounded_channel();
        let action = self.git_action_context(&self.repository, cancel, sender);
        let weak = Rc::downgrade(self);
        receive_on_ui(receiver, {
            let weak = weak.clone();
            move |progress| {
                if let Some(controller) = weak.upgrade() {
                    controller.task_progress(task, progress);
                }
            }
        });
        let turn = self.actions.reserve();
        self.spawn_result(
            move || {
                action.wait_for_turn(turn)?;
                work(&action)
            },
            move |result| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };
                let result = result.unwrap_or_else(|error| Err(task_failure(&error)));
                controller.end_task(task);
                match &result {
                    Ok(_) => controller.toasts.dismiss_reports_of(&label),
                    Err(error) if reports(error) => controller.report_failure(&label, error),
                    Err(_) => {}
                }
                controller.reload_all();
                finished(&controller, result);
            },
        );
    }

    pub(super) fn git_action_context(
        &self,
        repository: &Repository,
        cancel: CancelFlag,
        progress: UnboundedSender<Progress>,
    ) -> GitActionContext {
        let stopped = cancel.or(&self.closing);
        GitActionContext::new(
            repository.cancelled_by(cancel, stopped.clone()),
            stopped,
            Arc::clone(&self.github),
            self.snapshot().remotes.clone().unwrap_or_default(),
            self.network.clone(),
            self.actions.clone(),
            progress,
        )
    }

    fn begin_task(&self, label: &str, cancel: &CancelFlag) -> u64 {
        let id = self.next_task.get();
        self.next_task.set(id + 1);
        self.tasks.borrow_mut().push(BackgroundTask {
            id,
            label: label.to_owned(),
            progress: None,
            cancel: cancel.clone(),
        });
        self.show_tasks();
        id
    }

    fn task_progress(&self, id: u64, progress: Progress) {
        if let Some(task) = self
            .tasks
            .borrow_mut()
            .iter_mut()
            .find(|task| task.id == id)
        {
            task.progress = Some(progress);
        }
        self.show_tasks();
    }

    pub fn cancel_task(&self) {
        if let Some(task) = self.tasks.borrow().first() {
            task.cancel.cancel();
        }
        self.show_tasks();
    }

    fn end_task(&self, id: u64) {
        self.tasks.borrow_mut().retain(|task| task.id != id);
        self.show_tasks();
    }

    fn show_tasks(&self) {
        let tasks = self.tasks.borrow();
        self.window.set_task_count(count(tasks.len()));
        let Some(task) = tasks.first() else {
            return;
        };
        self.window.set_task_label(task.label.clone().into());
        let cancelling = task.cancel.is_cancelled();
        self.window.set_task_cancelling(cancelling);
        match &task.progress {
            _ if cancelling => {
                self.window.set_task_message("cancelling…".into());
                self.window.set_task_progress(-1.0);
            }
            Some(progress) => {
                self.window
                    .set_task_message(format!("{} {}%", progress.phase, progress.percent).into());
                self.window
                    .set_task_progress(f32::from(progress.percent) / 100.0);
            }
            None => {
                self.window.set_task_message("".into());
                self.window.set_task_progress(-1.0);
            }
        }
    }

    pub(super) fn report_failure(self: &Rc<Self>, label: &str, error: &gitrooter_git::Error) {
        tracing::warn!(%error, label, "git action failed");
        let notice = failure_notice(label, error);
        match error {
            gitrooter_git::Error::Cancelled => self.toasts.info(&notice.title, &notice.message),
            gitrooter_git::Error::StashConflict { .. } => {
                self.select_tab(WorkspaceTab::Changes);
                self.toasts
                    .error(&notice.title, &notice.message, &notice.details);
            }
            gitrooter_git::Error::Conflict { .. } => {
                self.select_tab(WorkspaceTab::Changes);
                self.toasts
                    .warning(&notice.title, &notice.message, &notice.details);
            }
            gitrooter_git::Error::AuthenticationFailed => self.toasts.error_with_action(
                &notice.title,
                &notice.message,
                &notice.details,
                ToastAction::SignIn,
            ),
            _ => self
                .toasts
                .error(&notice.title, &notice.message, &notice.details),
        }
        self.toasts.mark_newest_as_report_of(label);
    }
}
