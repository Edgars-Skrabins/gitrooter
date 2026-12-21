mod action_queue;
mod actions;
mod auto_fetch;
mod background;
mod bindings;
mod branch_tree;
mod branches;
mod change_routing;
mod changes;
mod diff_panes;
mod git_action;
mod history;
mod reload;
mod remotes;
mod sidebar;
mod sidebar_menu;
mod snapshot;
mod stashes;
mod sync;
mod sync_target;
mod tags;
mod title;
mod toasts;
mod view;
mod watching;
mod worktrees;

use std::cell::{Cell, Ref, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gitrooter_git::{
    CancelFlag, Head, HeadState, Operation, Progress, Repository, RepositoryPaths,
};
use gitrooter_github::GitHubAuth;
use gitrooter_store::{RepositoryEntry, RepositoryTab, Settings, WindowState};
use gitrooter_watch::ChangeSet;
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::JoinError;
use uuid::Uuid;

use crate::DiffPaneId;
use crate::app_context::{AppContext, OpenedRepository};
use crate::model_index::count;
use crate::relative_time::now_seconds;
use crate::theme::apply_theme;
use crate::windows::WindowController;
use crate::{
    RepositoryDialog, RepositoryWindow, SidebarRow, SidebarRowKind, ThemeMode, WorkspaceTab,
};

use action_queue::ActionQueue;
use auto_fetch::{FetchFailures, NetworkLock, fetch_interval, rescheduled};
use branches::BranchDialogs;
use change_routing::reloads_for;
use diff_panes::DiffPanes;
use reload::ReloadScheduler;
use remotes::RemotesState;
use sidebar::{
    EntryKind, SidebarData, SidebarEntry, SidebarState, sidebar_entries, workspace_badges,
};
use sidebar_menu::SidebarMenu;
use snapshot::load;
use stashes::StashesView;
use sync::SyncDialogs;
use title::{head_label, operation_label, window_title};
use watching::{WatchGenerations, Watching, canonical, watched_worktrees};

pub use background::{receive_on_ui, spawn_result, spawn_then, task_failure};
pub use branches::{CheckoutTarget, StartPoint};
pub use changes::ChangesView;
pub use git_action::{FailureNotice, GitActionContext, failure_notice};
pub use history::HistoryView;
pub use reload::{ReloadKind, ReloadSet};
pub use sidebar::SidebarTarget;
pub use snapshot::RepositorySnapshot;
pub use toasts::{ToastAction, Toasts};
pub use view::RepositoryView;
pub use worktrees::WorktreesView;

const FOCUS_POLL_INTERVAL: Duration = Duration::from_millis(400);
const WATCH_RETRY_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmation {
    pub title: String,
    pub message: String,
    pub confirm_text: String,
    pub danger: bool,
}

struct BackgroundTask {
    id: u64,
    label: String,
    progress: Option<Progress>,
    cancel: CancelFlag,
}

type Confirmed = Box<dyn FnOnce(&Rc<RepositoryController>)>;

pub struct RepositoryController {
    context: Weak<AppContext>,
    runtime: Handle,
    github: Arc<GitHubAuth>,
    entry: RepositoryEntry,
    window: RepositoryWindow,
    repository: Arc<Repository>,
    snapshot: RefCell<RepositorySnapshot>,
    reloads: RefCell<ReloadScheduler>,
    loaded_once: Cell<ReloadSet>,
    sidebar: RefCell<SidebarState>,
    sidebar_entries: RefCell<Vec<SidebarEntry>>,
    sidebar_rows: Rc<VecModel<SidebarRow>>,
    toasts: Rc<Toasts>,
    tasks: RefCell<Vec<BackgroundTask>>,
    next_task: Cell<u64>,
    confirmed: RefCell<Option<Confirmed>>,
    paths: RepositoryPaths,
    watching: Arc<Mutex<Option<Watching>>>,
    watch_generations: WatchGenerations,
    watch_failures: Cell<u32>,
    watch_retry: Timer,
    work_dir: RefCell<Option<PathBuf>>,
    fetch_failures: RefCell<FetchFailures>,
    auto_fetch_timer: Timer,
    auto_fetch_interval: Cell<Option<Duration>>,
    auto_fetch_running: Cell<bool>,
    network: NetworkLock,
    actions: ActionQueue,
    closing: CancelFlag,
    focus_timer: Timer,
    focused: Cell<bool>,
    opened_at: Instant,
    diff_panes: DiffPanes,
    history: HistoryView,
    changes: ChangesView,
    worktrees: WorktreesView,
    branch_dialogs: BranchDialogs,
    sync_dialogs: SyncDialogs,
    stashes: StashesView,
    remotes: RemotesState,
    sidebar_menu: RefCell<Option<SidebarMenu>>,
}

impl RepositoryController {
    pub fn new(context: &Rc<AppContext>, opened: OpenedRepository) -> anyhow::Result<Rc<Self>> {
        let opened_at = Instant::now();
        let OpenedRepository {
            entry,
            repository,
            paths,
        } = opened;
        let window = RepositoryWindow::new()?;
        apply_theme(&window, context.theme_mode());
        window.set_repository_name(entry.display_name.clone().into());
        window.set_repository_path(entry.path.display().to_string().into());
        window.set_window_title(entry.display_name.clone().into());
        let state = context.window_states().get(entry.id);
        if let Some(width) = state.sidebar_width {
            window.set_sidebar_width(width);
        }
        let diff_panes = DiffPanes::new();
        let controller = Rc::new_cyclic(|weak: &Weak<Self>| Self {
            context: Rc::downgrade(context),
            runtime: context.runtime().clone(),
            github: Arc::clone(context.github()),
            entry,
            window,
            repository: Arc::new(repository),
            snapshot: RefCell::new(RepositorySnapshot::default()),
            reloads: RefCell::new(ReloadScheduler::default()),
            loaded_once: Cell::new(ReloadSet::default()),
            sidebar: RefCell::new(SidebarState::default()),
            sidebar_entries: RefCell::new(Vec::new()),
            sidebar_rows: Rc::new(VecModel::default()),
            toasts: Toasts::new(),
            tasks: RefCell::new(Vec::new()),
            next_task: Cell::new(0),
            confirmed: RefCell::new(None),
            paths,
            watching: Arc::new(Mutex::new(None)),
            watch_generations: WatchGenerations::default(),
            watch_failures: Cell::new(0),
            watch_retry: Timer::default(),
            work_dir: RefCell::new(None),
            fetch_failures: RefCell::new(FetchFailures::default()),
            auto_fetch_timer: Timer::default(),
            auto_fetch_interval: Cell::new(None),
            auto_fetch_running: Cell::new(false),
            network: NetworkLock::default(),
            actions: ActionQueue::default(),
            closing: CancelFlag::new(),
            focus_timer: Timer::default(),
            focused: Cell::new(true),
            opened_at,
            history: HistoryView::new(weak.clone(), diff_panes.get(DiffPaneId::History)),
            changes: ChangesView::new(weak.clone(), diff_panes.get(DiffPaneId::Changes)),
            worktrees: WorktreesView::new(weak.clone(), diff_panes.get(DiffPaneId::Worktrees)),
            branch_dialogs: BranchDialogs::default(),
            sync_dialogs: SyncDialogs::default(),
            stashes: StashesView::new(weak.clone(), diff_panes.get(DiffPaneId::Stash)),
            remotes: RemotesState::default(),
            diff_panes,
            sidebar_menu: RefCell::new(None),
        });
        controller
            .window
            .set_sidebar_rows(ModelRc::from(Rc::clone(&controller.sidebar_rows)));
        controller.window.set_toasts(controller.toasts.model());
        controller.bind();
        controller.start_diff_panes();
        controller.show_tab(workspace_tab(state.selected_tab));
        controller.refresh();
        controller.reload_all();
        controller.start_watching();
        controller.schedule_auto_fetch();
        controller.track_focus();
        for view in controller.views() {
            view.start();
        }
        controller.log_first_frame();
        Ok(controller)
    }

    pub fn id(&self) -> Uuid {
        self.entry.id
    }

    pub fn entry(&self) -> &RepositoryEntry {
        &self.entry
    }

    pub fn repository(&self) -> &Arc<Repository> {
        &self.repository
    }

    pub fn runtime(&self) -> &Handle {
        &self.runtime
    }

    pub fn snapshot(&self) -> Ref<'_, RepositorySnapshot> {
        self.snapshot.borrow()
    }

    pub fn toasts(&self) -> &Toasts {
        &self.toasts
    }

    pub fn context(&self) -> Option<Rc<AppContext>> {
        self.context.upgrade()
    }

    pub fn settings(&self) -> Settings {
        self.context()
            .map(|context| context.settings())
            .unwrap_or_default()
    }

    pub fn window_state(&self) -> WindowState {
        self.context()
            .map(|context| context.window_states().get(self.entry.id))
            .unwrap_or_default()
    }

    pub fn update_window_state(&self, change: impl FnOnce(&mut WindowState)) {
        if let Some(context) = self.context() {
            context.window_states().update(self.entry.id, change);
        }
    }

    pub fn save_view_choice(&self, key: &str, chosen: bool) {
        self.update_window_state(|state| state.set_view_choice(key, chosen));
    }

    pub fn work_dir(&self) -> PathBuf {
        self.snapshot()
            .info
            .as_ref()
            .and_then(|info| info.work_dir.clone())
            .unwrap_or_else(|| self.entry.path.clone())
    }

    pub fn spawn<T, W, A>(&self, work: W, apply: A)
    where
        T: Send + 'static,
        W: FnOnce() -> T + Send + 'static,
        A: FnOnce(T) + 'static,
    {
        spawn_then(&self.runtime, work, apply);
    }

    pub fn spawn_result<T, W, F>(&self, work: W, finish: F)
    where
        T: Send + 'static,
        W: FnOnce() -> T + Send + 'static,
        F: FnOnce(Result<T, JoinError>) + 'static,
    {
        spawn_result(&self.runtime, work, finish);
    }

    pub fn select_tab(self: &Rc<Self>, tab: WorkspaceTab) {
        let left_stash = self.close_stash();
        if self.window.get_selected_tab() == tab && !left_stash {
            self.window.set_sidebar_selected_id(view_id(tab).into());
            return;
        }
        self.show_tab(tab);
        self.update_window_state(|state| state.selected_tab = repository_tab(tab));
        self.view(tab).on_shown();
    }

    pub fn reload(self: &Rc<Self>, kind: ReloadKind) {
        if self.reloads.borrow_mut().request(kind) {
            self.start_reload(kind);
        }
    }

    pub fn reload_set(self: &Rc<Self>, kinds: ReloadSet) {
        for kind in kinds.iter() {
            self.reload(kind);
        }
    }

    pub fn reload_all(self: &Rc<Self>) {
        self.reload_set(ReloadSet::all());
    }

    pub fn confirm(
        self: &Rc<Self>,
        confirmation: Confirmation,
        confirmed: impl FnOnce(&Rc<Self>) + 'static,
    ) {
        if !self.settings().confirm_destructive {
            confirmed(self);
            return;
        }
        self.window.set_confirm_title(confirmation.title.into());
        self.window.set_confirm_message(confirmation.message.into());
        self.window
            .set_confirm_text(confirmation.confirm_text.into());
        self.window.set_confirm_danger(confirmation.danger);
        *self.confirmed.borrow_mut() = Some(Box::new(confirmed));
        self.window.set_dialog(RepositoryDialog::Confirm);
    }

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
                    Ok(_) => controller.toasts.dismiss_failures(&label),
                    Err(error) if reports(error) => controller.report_failure(&label, error),
                    Err(_) => {}
                }
                controller.reload_all();
                finished(&controller, result);
            },
        );
    }

    fn git_action_context(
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

    pub fn expected_head(&self) -> Option<HeadState> {
        let head = self.snapshot().head_state();
        if head.is_none() {
            self.toasts.info(
                "Still loading",
                "The current branch is being read. Try again in a moment.",
            );
        }
        head
    }

    fn views(&self) -> [&dyn RepositoryView; 4] {
        [&self.history, &self.changes, &self.worktrees, &self.stashes]
    }

    fn view(&self, tab: WorkspaceTab) -> &dyn RepositoryView {
        match tab {
            WorkspaceTab::History => &self.history,
            WorkspaceTab::Changes => &self.changes,
            WorkspaceTab::Worktrees => &self.worktrees,
        }
    }

    fn view_of(&self, pane: DiffPaneId) -> &dyn RepositoryView {
        match pane {
            DiffPaneId::History => &self.history,
            DiffPaneId::Changes => &self.changes,
            DiffPaneId::Worktrees => &self.worktrees,
            DiffPaneId::Stash => &self.stashes,
        }
    }

    fn show_tab(&self, tab: WorkspaceTab) {
        self.window.set_selected_tab(tab);
        self.window.set_sidebar_selected_id(view_id(tab).into());
    }

    fn start_reload(self: &Rc<Self>, kind: ReloadKind) {
        let repository = Arc::clone(&self.repository);
        let weak = Rc::downgrade(self);
        self.spawn_result(
            move || load(&repository, kind),
            move |result| {
                if let Some(controller) = weak.upgrade() {
                    let result = result.unwrap_or_else(|error| {
                        let error = task_failure(&error);
                        controller.toasts.error(
                            "Could not load repository data",
                            &failure_notice("Reload", &error).message,
                            "",
                        );
                        Err(error)
                    });
                    controller.reload_finished(kind, result);
                }
            },
        );
    }

    fn reload_finished(
        self: &Rc<Self>,
        kind: ReloadKind,
        result: gitrooter_git::Result<snapshot::Loaded>,
    ) {
        match result {
            Ok(loaded) => self.snapshot.borrow_mut().apply(loaded),
            Err(error) => tracing::warn!(%error, ?kind, "could not reload repository data"),
        }
        self.note_first_load(kind);
        if kind == ReloadKind::Worktrees {
            self.sync_watches();
        }
        self.refresh();
        for view in self.views() {
            view.on_reloaded(kind);
        }
        if self.reloads.borrow_mut().finish(kind) {
            self.start_reload(kind);
        }
    }

    fn note_first_load(&self, kind: ReloadKind) {
        let mut loaded = self.loaded_once.get();
        if loaded.contains(kind) {
            return;
        }
        loaded.insert(kind);
        self.loaded_once.set(loaded);
        let elapsed = self.opened_at.elapsed().as_millis();
        tracing::info!(?kind, elapsed_ms = elapsed, "repository data arrived");
        if loaded == ReloadSet::all() {
            tracing::info!(elapsed_ms = elapsed, "repository window fully loaded");
        }
    }

    fn refresh(&self) {
        let snapshot = self.snapshot();
        let head = snapshot.info.as_ref().map(|info| &info.head);
        self.window
            .set_window_title(window_title(&self.entry.display_name, head).into());
        self.window
            .set_branch_label(head.map(head_label).unwrap_or_default().into());
        self.window
            .set_has_branch(matches!(head, Some(Head::Branch(_))));
        let operation = snapshot
            .info
            .as_ref()
            .map_or(Operation::None, |info| info.operation);
        self.window.set_operation(operation_label(operation).into());
        self.window
            .set_operation_can_continue(operation != Operation::Bisect);
        self.window
            .set_operation_conflicts(count(snapshot.conflict_count()));
        let (ahead, behind) = snapshot.ahead_behind();
        self.window.set_ahead(count(ahead));
        self.window.set_behind(count(behind));
        self.window
            .set_upstream(snapshot.upstream().unwrap_or_default().into());
        self.window.set_changed_files(count(
            snapshot
                .status
                .as_ref()
                .map_or(0, |status| status.files.len()),
        ));
        let badges = workspace_badges(
            ahead,
            snapshot.status.as_ref(),
            snapshot.worktrees.as_deref(),
        );
        let data = SidebarData {
            badges: &badges,
            branches: snapshot.branches.as_deref(),
            remotes: snapshot.remotes.as_deref(),
            tags: snapshot.tags.as_deref(),
            stashes: snapshot.stashes.as_deref(),
            now: now_seconds(),
        };
        let entries = sidebar_entries(&data, &self.sidebar.borrow());
        drop(snapshot);
        self.show_sidebar(entries);
    }

    fn show_sidebar(&self, entries: Vec<SidebarEntry>) {
        if *self.sidebar_entries.borrow() == entries {
            return;
        }
        let rows: Vec<SidebarRow> = entries.iter().map(sidebar_row).collect();
        *self.sidebar_entries.borrow_mut() = entries;
        self.sidebar_rows.set_vec(rows);
    }

    fn start_watching(self: &Rc<Self>) {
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

    fn sync_watches(self: &Rc<Self>) {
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

    fn report_failure(self: &Rc<Self>, label: &str, error: &gitrooter_git::Error) {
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
    }

    pub fn settings_changed(self: &Rc<Self>) {
        let minutes = self.settings().fetch_interval_minutes;
        if let Some(interval) = rescheduled(self.auto_fetch_interval.get(), minutes) {
            self.start_auto_fetch_timer(interval);
        }
    }

    fn schedule_auto_fetch(self: &Rc<Self>) {
        self.start_auto_fetch_timer(fetch_interval(self.settings().fetch_interval_minutes));
    }

    fn start_auto_fetch_timer(self: &Rc<Self>, interval: Option<Duration>) {
        self.auto_fetch_interval.set(interval);
        let Some(interval) = interval else {
            self.auto_fetch_timer.stop();
            return;
        };
        let weak = Rc::downgrade(self);
        self.auto_fetch_timer
            .start(TimerMode::Repeated, interval, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.auto_fetch();
                }
            });
    }

    fn network_action_running(&self) -> bool {
        self.auto_fetch_running.get()
            || self.window.get_fetch_running()
            || self.window.get_pull_running()
            || self.window.get_push_running()
    }

    fn auto_fetch(self: &Rc<Self>) {
        let has_remotes = self
            .snapshot()
            .remotes
            .as_ref()
            .is_some_and(|remotes| !remotes.is_empty());
        if self.network_action_running() || !has_remotes {
            return;
        }
        self.auto_fetch_running.set(true);
        let (sender, _) = unbounded_channel();
        let silent = self.repository.without_prompts();
        let action = self.git_action_context(&silent, CancelFlag::new(), sender);
        let weak = Rc::downgrade(self);
        self.spawn_result(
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
                controller.auto_fetch_running.set(false);
                let result = match result {
                    Ok(None | Some(Err(gitrooter_git::Error::Cancelled))) => return,
                    Ok(Some(result)) => result,
                    Err(error) => Err(task_failure(&error)),
                };
                if let Err(error) = &result {
                    tracing::warn!(%error, "automatic fetch failed");
                }
                let notify = controller
                    .fetch_failures
                    .borrow_mut()
                    .record(result.is_ok());
                if let (true, Err(error)) = (notify, &result) {
                    let notice = failure_notice("Automatic fetch", error);
                    controller.toasts.error(
                        "Automatic fetch failed twice",
                        &notice.message,
                        &notice.details,
                    );
                }
                controller.reload(ReloadKind::Branches);
            },
        );
    }

    fn track_focus(self: &Rc<Self>) {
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

    fn log_first_frame(&self) {
        let opened_at = self.opened_at;
        let repository = self.entry.display_name.clone();
        Timer::single_shot(Duration::ZERO, move || {
            tracing::info!(
                repository,
                elapsed_ms = opened_at.elapsed().as_millis(),
                "repository window shown"
            );
        });
    }
}

impl Drop for RepositoryController {
    fn drop(&mut self) {
        self.closing.cancel();
    }
}

impl WindowController for RepositoryController {
    type Component = RepositoryWindow;

    fn component(&self) -> &RepositoryWindow {
        &self.window
    }

    fn apply_theme(&self, mode: ThemeMode) {
        apply_theme(&self.window, mode);
    }
}

fn view_id(tab: WorkspaceTab) -> &'static str {
    match tab {
        WorkspaceTab::History => sidebar::VIEW_HISTORY,
        WorkspaceTab::Changes => sidebar::VIEW_CHANGES,
        WorkspaceTab::Worktrees => sidebar::VIEW_WORKTREES,
    }
}

fn workspace_tab(tab: RepositoryTab) -> WorkspaceTab {
    match tab {
        RepositoryTab::History => WorkspaceTab::History,
        RepositoryTab::Changes => WorkspaceTab::Changes,
        RepositoryTab::Worktrees => WorkspaceTab::Worktrees,
    }
}

fn repository_tab(tab: WorkspaceTab) -> RepositoryTab {
    match tab {
        WorkspaceTab::History => RepositoryTab::History,
        WorkspaceTab::Changes => RepositoryTab::Changes,
        WorkspaceTab::Worktrees => RepositoryTab::Worktrees,
    }
}

fn sidebar_row(entry: &SidebarEntry) -> SidebarRow {
    SidebarRow {
        kind: match entry.kind {
            EntryKind::Section => SidebarRowKind::Section,
            EntryKind::View => SidebarRowKind::View,
            EntryKind::Folder => SidebarRowKind::Folder,
            EntryKind::Branch => SidebarRowKind::Branch,
            EntryKind::Remote => SidebarRowKind::Remote,
            EntryKind::RemoteBranch => SidebarRowKind::RemoteBranch,
            EntryKind::Tag => SidebarRowKind::Tag,
            EntryKind::Stash => SidebarRowKind::Stash,
            EntryKind::Placeholder => SidebarRowKind::Placeholder,
        },
        id: entry.id.clone().into(),
        text: entry.text.clone().into(),
        detail: entry.detail.clone().into(),
        badge: entry.badge.clone().into(),
        depth: count(entry.depth),
        expandable: entry.expandable,
        expanded: entry.expanded,
        current: entry.current,
        elsewhere: entry.elsewhere,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_map_to_stored_tabs_and_back() {
        for tab in [
            WorkspaceTab::History,
            WorkspaceTab::Changes,
            WorkspaceTab::Worktrees,
        ] {
            assert_eq!(workspace_tab(repository_tab(tab)), tab);
        }
        assert_eq!(view_id(WorkspaceTab::Changes), sidebar::VIEW_CHANGES);
    }
}
