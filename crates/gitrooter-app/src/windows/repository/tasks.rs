use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::{CancelFlag, Progress, Repository};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::model_index::count;
use crate::tasks::{receive_on_ui, task_failure};
use crate::windows::repository::RepositoryController;
use crate::windows::repository::git_action::{GitActionContext, failure_notice};
use crate::windows::repository::reload::{ReloadKind, ReloadSet};
use crate::windows::repository::workspace::{Command, Confirmation, Workspace};
use crate::windows::toasts::ToastAction;
use crate::{RepositoryWindow, WorkspaceTab};

struct BackgroundTask {
    id: u64,
    label: String,
    progress: Option<Progress>,
    cancel: CancelFlag,
}

#[derive(Default)]
pub(super) struct BackgroundTasks {
    running: RefCell<Vec<BackgroundTask>>,
    next: Cell<u64>,
}

impl BackgroundTasks {
    fn begin(&self, label: &str, cancel: &CancelFlag) -> u64 {
        let id = self.next.get();
        self.next.set(id + 1);
        self.running.borrow_mut().push(BackgroundTask {
            id,
            label: label.to_owned(),
            progress: None,
            cancel: cancel.clone(),
        });
        id
    }

    fn progress(&self, id: u64, progress: Progress) {
        let mut running = self.running.borrow_mut();
        if let Some(task) = running.iter_mut().find(|task| task.id == id) {
            task.progress = Some(progress);
        }
    }

    fn cancel_first(&self) {
        if let Some(task) = self.running.borrow().first() {
            task.cancel.cancel();
        }
    }

    fn end(&self, id: u64) {
        self.running.borrow_mut().retain(|task| task.id != id);
    }

    fn show(&self, window: &RepositoryWindow) {
        let running = self.running.borrow();
        window.set_task_count(count(running.len()));
        let Some(task) = running.first() else {
            return;
        };
        let cancelling = task.cancel.is_cancelled();
        let (message, progress) = match &task.progress {
            _ if cancelling => ("cancelling…".to_owned(), -1.0),
            Some(progress) => (
                format!("{} {}%", progress.phase, progress.percent),
                f32::from(progress.percent) / 100.0,
            ),
            None => (String::new(), -1.0),
        };
        window.set_task_label(task.label.clone().into());
        window.set_task_cancelling(cancelling);
        window.set_task_message(message.into());
        window.set_task_progress(progress);
    }
}

impl Workspace {
    pub fn run_git_action<T, W>(self: &Rc<Self>, label: impl Into<String>, work: W)
    where
        T: Send + 'static,
        W: FnOnce(&GitActionContext) -> gitrooter_git::Result<T> + Send + 'static,
    {
        self.run_git_action_then(label, work, |_, _| {});
    }

    pub fn run_index_action<T, W>(self: &Rc<Self>, label: impl Into<String>, work: W)
    where
        T: Send + 'static,
        W: FnOnce(&GitActionContext) -> gitrooter_git::Result<T> + Send + 'static,
    {
        let after = ReloadSet::from_iter([ReloadKind::Status]);
        self.run_action(label, work, after, |_| true, |_, _| {});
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
        self.run_action(label, work, ReloadSet::all(), reports, finished);
    }

    fn run_action<T, W, R, F>(
        self: &Rc<Self>,
        label: impl Into<String>,
        work: W,
        reloads: ReloadSet,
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
        let task = self.tasks.begin(&label, &cancel);
        self.show_tasks();
        let (sender, receiver) = unbounded_channel();
        let action = self.git_action_context(&self.repository, cancel, sender);
        let weak = Rc::downgrade(self);
        receive_on_ui(receiver, {
            let weak = weak.clone();
            move |progress| {
                if let Some(workspace) = weak.upgrade() {
                    workspace.tasks.progress(task, progress);
                    workspace.show_tasks();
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
                let Some(workspace) = weak.upgrade() else {
                    return;
                };
                let result = result.unwrap_or_else(|error| Err(task_failure(&error)));
                workspace.tasks.end(task);
                workspace.show_tasks();
                match &result {
                    Ok(_) => workspace.toasts.dismiss_reports_of(&label),
                    Err(error) if reports(error) => workspace.report_failure(&label, error),
                    Err(_) => {}
                }
                let reloads = if result.is_ok() {
                    reloads
                } else {
                    ReloadSet::all()
                };
                workspace.request(Command::Reload(reloads));
                finished(&workspace, result);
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

    fn show_tasks(&self) {
        self.tasks.show(&self.window);
    }

    pub fn cancel_task(&self) {
        self.tasks.cancel_first();
        self.show_tasks();
    }

    pub(super) fn report_failure(&self, label: &str, error: &gitrooter_git::Error) {
        tracing::warn!(%error, label, "git action failed");
        if matches!(error, gitrooter_git::Error::IdentityUnknown) {
            self.request(Command::AskIdentity(label.to_owned()));
            return;
        }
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

impl RepositoryController {
    pub(super) fn run_git_action_then<T, W, F>(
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

    pub(super) fn run_git_action_filtered<T, W, R, F>(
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
        let weak = Rc::downgrade(self);
        self.workspace
            .run_git_action_filtered(label, work, reports, move |_, result| {
                if let Some(controller) = weak.upgrade() {
                    finished(&controller, result);
                }
            });
    }

    pub(super) fn confirm(
        self: &Rc<Self>,
        confirmation: Confirmation,
        confirmed: impl FnOnce(&Rc<Self>) + 'static,
    ) {
        let weak = Rc::downgrade(self);
        self.workspace.confirm(confirmation, move |_| {
            if let Some(controller) = weak.upgrade() {
                confirmed(&controller);
            }
        });
    }

    pub(super) fn ask(
        self: &Rc<Self>,
        confirmation: Confirmation,
        confirmed: impl FnOnce(&Rc<Self>) + 'static,
    ) {
        let weak = Rc::downgrade(self);
        self.workspace.ask(confirmation, move |_| {
            if let Some(controller) = weak.upgrade() {
                confirmed(&controller);
            }
        });
    }
}
