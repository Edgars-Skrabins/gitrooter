mod action_queue;
mod actions;
mod auto_fetch;
mod bindings;
mod branch_tree;
mod branches;
mod change_routing;
mod changes;
mod diff_panes;
mod fetching;
mod files;
mod git_action;
mod history;
mod identity;
mod live_refresh;
mod model_sync;
mod pull_requests;
mod reload;
mod remotes;
mod sidebar;
mod sidebar_menu;
mod sidebar_panel;
mod snapshot;
mod stashes;
mod sync;
mod sync_target;
mod tags;
mod tasks;
mod title;
mod view;
mod watching;
mod worktrees;

use std::cell::{Ref, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gitrooter_git::{CancelFlag, Head, HeadState, Operation, Repository, RepositoryPaths};
use gitrooter_github::GitHubAuth;
use gitrooter_store::{RepositoryEntry, RepositoryTab, Settings, WindowState};
use slint::Timer;
use tokio::runtime::Handle;
use tokio::task::JoinError;
use uuid::Uuid;

use crate::app_context::{AppContext, OpenedRepository};
use crate::model_index::count;
use crate::relative_time::now_seconds;
use crate::tasks::{spawn_result, spawn_then, task_failure};
use crate::theme::{ThemeChoice, apply_theme};
use crate::windows::WindowController;
use crate::windows::repository::action_queue::ActionQueue;
use crate::windows::repository::auto_fetch::NetworkLock;
use crate::windows::repository::branches::BranchDialogs;
use crate::windows::repository::diff_panes::DiffPanes;
use crate::windows::repository::fetching::AutoFetch;
use crate::windows::repository::files::FilesView;
use crate::windows::repository::identity::IdentityQuestion;
use crate::windows::repository::live_refresh::LiveRefresh;
use crate::windows::repository::pull_requests::PullRequestsView;
use crate::windows::repository::reload::Reloads;
use crate::windows::repository::remotes::RemotesState;
use crate::windows::repository::sidebar::{SidebarData, workspace_badges};
use crate::windows::repository::sidebar_panel::SidebarPanel;
use crate::windows::repository::snapshot::load;
use crate::windows::repository::stashes::StashesView;
use crate::windows::repository::sync::SyncDialogs;
use crate::windows::repository::tasks::BackgroundTasks;
use crate::windows::repository::title::{head_label, operation_label, window_title};
use crate::windows::toasts::Toasts;
use crate::{DiffPaneId, RepositoryDialog, RepositoryWindow, WorkspaceTab};

pub use branches::{CheckoutTarget, StartPoint};
pub use changes::ChangesView;
pub use git_action::{FailureNotice, GitActionContext, failure_notice};
pub use history::HistoryView;
pub use reload::{ReloadKind, ReloadSet};
pub use sidebar::SidebarTarget;
pub use snapshot::RepositorySnapshot;
pub use sync_target::PushTarget;
pub use view::RepositoryView;
pub use worktrees::WorktreesView;

const RELOAD: &str = "Refresh";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmation {
    pub title: String,
    pub message: String,
    pub confirm_text: String,
    pub danger: bool,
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
    reloads: Reloads,
    sidebar: SidebarPanel,
    toasts: Rc<Toasts>,
    tasks: BackgroundTasks,
    confirmed: RefCell<Option<Confirmed>>,
    paths: RepositoryPaths,
    live: LiveRefresh,
    auto_fetch: AutoFetch,
    network: NetworkLock,
    actions: ActionQueue,
    closing: CancelFlag,
    opened_at: Instant,
    diff_panes: DiffPanes,
    history: HistoryView,
    changes: ChangesView,
    worktrees: WorktreesView,
    branch_dialogs: BranchDialogs,
    sync_dialogs: SyncDialogs,
    stashes: StashesView,
    files: FilesView,
    pull_requests: PullRequestsView,
    remotes: RemotesState,
    identity: IdentityQuestion,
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
        apply_theme(&window, context.theme());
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
            reloads: Reloads::default(),
            sidebar: SidebarPanel::default(),
            toasts: Toasts::new(),
            tasks: BackgroundTasks::default(),
            confirmed: RefCell::new(None),
            paths,
            live: LiveRefresh::default(),
            auto_fetch: AutoFetch::default(),
            network: NetworkLock::default(),
            actions: ActionQueue::default(),
            closing: CancelFlag::new(),
            opened_at,
            history: HistoryView::new(weak.clone(), diff_panes.get(DiffPaneId::History)),
            changes: ChangesView::new(weak.clone(), diff_panes.get(DiffPaneId::Changes)),
            worktrees: WorktreesView::new(weak.clone(), diff_panes.get(DiffPaneId::Worktrees)),
            branch_dialogs: BranchDialogs::default(),
            sync_dialogs: SyncDialogs::default(),
            stashes: StashesView::new(weak.clone(), diff_panes.get(DiffPaneId::Stash)),
            files: FilesView::new(weak.clone(), diff_panes.get(DiffPaneId::File)),
            pull_requests: PullRequestsView::new(
                weak.clone(),
                diff_panes.get(DiffPaneId::PullRequest),
            ),
            remotes: RemotesState::default(),
            identity: IdentityQuestion::default(),
            diff_panes,
        });
        controller
            .window
            .set_sidebar_rows(controller.sidebar.rows());
        controller.window.set_toasts(controller.toasts.model());
        controller.bind();
        controller.start_diff_panes();
        controller.show_tab(workspace_tab(state.selected_tab));
        controller.refresh();
        controller.reload_all();
        controller.start_watching();
        controller.schedule_auto_fetch();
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

    pub fn is_busy(&self) -> bool {
        self.window.get_task_count() > 0
            || self.window.get_operation_busy()
            || self.window.get_dialog_busy()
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
        let left_file = self.close_file();
        let left_stash = self.close_stash();
        if self.window.get_selected_tab() == tab && !left_stash && !left_file {
            self.window.set_sidebar_selected_id(view_id(tab).into());
            return;
        }
        self.show_tab(tab);
        self.update_window_state(|state| state.selected_tab = repository_tab(tab));
        self.view(tab).on_shown();
    }

    pub fn reload(self: &Rc<Self>, kind: ReloadKind) {
        if self.reloads.request(kind) {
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
        if self.settings().confirm_destructive {
            self.ask(confirmation, confirmed);
        } else {
            confirmed(self);
        }
    }

    pub fn ask(
        self: &Rc<Self>,
        confirmation: Confirmation,
        confirmed: impl FnOnce(&Rc<Self>) + 'static,
    ) {
        self.window.set_confirm_title(confirmation.title.into());
        self.window.set_confirm_message(confirmation.message.into());
        self.window
            .set_confirm_text(confirmation.confirm_text.into());
        self.window.set_confirm_danger(confirmation.danger);
        *self.confirmed.borrow_mut() = Some(Box::new(confirmed));
        self.window.set_dialog(RepositoryDialog::Confirm);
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

    fn views(&self) -> [&dyn RepositoryView; 6] {
        [
            &self.history,
            &self.changes,
            &self.worktrees,
            &self.stashes,
            &self.files,
            &self.pull_requests,
        ]
    }

    fn view(&self, tab: WorkspaceTab) -> &dyn RepositoryView {
        match tab {
            WorkspaceTab::History => &self.history,
            WorkspaceTab::Changes => &self.changes,
            WorkspaceTab::Worktrees => &self.worktrees,
            WorkspaceTab::PullRequests => &self.pull_requests,
        }
    }

    fn view_of(&self, pane: DiffPaneId) -> &dyn RepositoryView {
        match pane {
            DiffPaneId::History => &self.history,
            DiffPaneId::Changes => &self.changes,
            DiffPaneId::Worktrees => &self.worktrees,
            DiffPaneId::Stash => &self.stashes,
            DiffPaneId::File => &self.files,
            DiffPaneId::PullRequest => &self.pull_requests,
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
                    let result = result.unwrap_or_else(|error| Err(task_failure(&error)));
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
            Ok(loaded) => {
                self.snapshot.borrow_mut().apply(loaded);
                if self.reloads.recovered(kind) {
                    self.toasts.dismiss_reports_of(RELOAD);
                }
            }
            Err(error) => {
                tracing::warn!(%error, ?kind, "could not reload repository data");
                if self.reloads.failed(kind) {
                    self.toasts.error(
                        "Could not refresh the repository",
                        &failure_notice(RELOAD, &error).message,
                        "",
                    );
                    self.toasts.mark_newest_as_report_of(RELOAD);
                }
            }
        }
        self.note_first_load(kind);
        if kind == ReloadKind::Worktrees {
            self.sync_watches();
        }
        self.refresh();
        for view in self.views() {
            view.on_reloaded(kind);
        }
        if self.reloads.finish(kind) {
            self.start_reload(kind);
        }
    }

    fn note_first_load(&self, kind: ReloadKind) {
        let Some(loaded) = self.reloads.first_load(kind) else {
            return;
        };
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
        self.window.set_operation_can_skip(matches!(
            operation,
            Operation::Rebase | Operation::CherryPick | Operation::Revert
        ));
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
            self.pull_requests.open_count(),
        );
        let pull_requests = self.pull_requests.branch_numbers();
        let data = SidebarData {
            badges: &badges,
            branches: snapshot.branches.as_deref(),
            remotes: snapshot.remotes.as_deref(),
            tags: snapshot.tags.as_deref(),
            stashes: snapshot.stashes.as_deref(),
            pull_requests: &pull_requests,
            now: now_seconds(),
        };
        self.sidebar.show(&data);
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

    fn apply_theme(&self, theme: ThemeChoice) {
        apply_theme(&self.window, theme);
    }
}

fn view_id(tab: WorkspaceTab) -> &'static str {
    match tab {
        WorkspaceTab::History => sidebar::VIEW_HISTORY,
        WorkspaceTab::Changes => sidebar::VIEW_CHANGES,
        WorkspaceTab::Worktrees => sidebar::VIEW_WORKTREES,
        WorkspaceTab::PullRequests => sidebar::VIEW_PULL_REQUESTS,
    }
}

fn workspace_tab(tab: RepositoryTab) -> WorkspaceTab {
    match tab {
        RepositoryTab::History => WorkspaceTab::History,
        RepositoryTab::Changes => WorkspaceTab::Changes,
        RepositoryTab::Worktrees => WorkspaceTab::Worktrees,
        RepositoryTab::PullRequests => WorkspaceTab::PullRequests,
    }
}

fn repository_tab(tab: WorkspaceTab) -> RepositoryTab {
    match tab {
        WorkspaceTab::History => RepositoryTab::History,
        WorkspaceTab::Changes => RepositoryTab::Changes,
        WorkspaceTab::Worktrees => RepositoryTab::Worktrees,
        WorkspaceTab::PullRequests => RepositoryTab::PullRequests,
    }
}
