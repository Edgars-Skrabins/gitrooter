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
mod handlers;
mod history;
mod identity;
mod live_refresh;
mod model_sync;
mod opening;
mod overview;
mod preferences;
mod pull_requests;
mod ref_menu;
mod ref_panel;
mod ref_tree;
mod reload;
mod reloading;
mod remotes;
mod snapshot;
mod stashes;
mod sync;
mod sync_target;
mod tabs;
mod tags;
mod tasks;
mod title;
mod view;
#[cfg(test)]
mod view_tests;
mod watching;
mod workspace;
mod worktrees;

use std::rc::Rc;
use std::time::{Duration, Instant};

use gitrooter_store::{RepositoryEntry, RepositoryTab};
use slint::{ComponentHandle, Timer, TimerMode};
use uuid::Uuid;

use crate::app_context::{AppContext, OpenedRepository};
use crate::theme::{ThemeChoice, apply_theme};
use crate::windows::WindowController;
use crate::windows::repository::branches::{BranchDialogs, BranchesView};
use crate::windows::repository::diff_panes::DiffPanes;
use crate::windows::repository::fetching::AutoFetch;
use crate::windows::repository::files::FilesView;
use crate::windows::repository::identity::IdentityQuestion;
use crate::windows::repository::live_refresh::LiveRefresh;
use crate::windows::repository::pull_requests::PullRequestsView;
use crate::windows::repository::ref_panel::RefPanel;
use crate::windows::repository::reload::Reloads;
use crate::windows::repository::remotes::RemotesState;
use crate::windows::repository::stashes::StashesView;
use crate::windows::repository::sync::SyncDialogs;
use crate::windows::toasts::Toasts;
use crate::{
    BranchesViewState, DiffPaneId, RepositoryTabRow, RepositoryWindow, SettingsState, WorkspaceTab,
};

pub use branches::{CheckoutTarget, StartPoint};
pub use changes::ChangesView;
pub use git_action::{FailureNotice, GitActionContext, failure_notice};
pub use history::HistoryView;
pub use ref_tree::RefTarget;
pub use reload::{ReloadKind, ReloadSet};
pub use snapshot::RepositorySnapshot;
pub use sync_target::PushTarget;
pub use view::RepositoryView;
pub use workspace::{Command, Confirmation, RefCommand, Workspace};
pub use worktrees::WorktreesView;

const TAB_COLORS: usize = 8;
const RELOAD: &str = "Refresh";
const CLOCK_INTERVAL: Duration = Duration::from_secs(30);

pub struct RepositoryController {
    workspace: Rc<Workspace>,
    reloads: Reloads,
    ref_panel: RefPanel,
    live: LiveRefresh,
    auto_fetch: AutoFetch,
    clock: Timer,
    opened_at: Instant,
    diff_panes: DiffPanes,
    history: Rc<HistoryView>,
    changes: Rc<ChangesView>,
    worktrees: Rc<WorktreesView>,
    branch_dialogs: BranchDialogs,
    sync_dialogs: SyncDialogs,
    branches: Rc<BranchesView>,
    stashes: Rc<StashesView>,
    files: Rc<FilesView>,
    pull_requests: Rc<PullRequestsView>,
    remotes: RemotesState,
    identity: IdentityQuestion,
}

impl RepositoryController {
    pub fn new(
        context: &Rc<AppContext>,
        opened: OpenedRepository,
        existing: Option<&slint::Window>,
    ) -> anyhow::Result<Rc<Self>> {
        let opened_at = Instant::now();
        let workspace = Workspace::new(context, opened, existing)?;
        let state = workspace.window_state();
        let diff_panes = DiffPanes::new();
        let controller = Rc::new(Self {
            reloads: Reloads::default(),
            ref_panel: RefPanel::default(),
            live: LiveRefresh::default(),
            auto_fetch: AutoFetch::default(),
            clock: Timer::default(),
            opened_at,
            history: HistoryView::new(&workspace, diff_panes.get(DiffPaneId::History)),
            changes: ChangesView::new(&workspace, diff_panes.get(DiffPaneId::Changes)),
            worktrees: WorktreesView::new(&workspace, diff_panes.get(DiffPaneId::Worktrees)),
            branch_dialogs: BranchDialogs::default(),
            sync_dialogs: SyncDialogs::default(),
            branches: BranchesView::new(&workspace, diff_panes.get(DiffPaneId::Branch)),
            stashes: StashesView::new(&workspace, diff_panes.get(DiffPaneId::Stash)),
            files: FilesView::new(&workspace, diff_panes.get(DiffPaneId::File)),
            pull_requests: PullRequestsView::new(
                &workspace,
                diff_panes.get(DiffPaneId::PullRequest),
            ),
            remotes: RemotesState::default(),
            identity: IdentityQuestion::default(),
            diff_panes,
            workspace,
        });
        controller
            .workspace
            .window
            .global::<BranchesViewState>()
            .set_rows(controller.ref_panel.rows());
        controller.handle_commands();
        controller.bind();
        controller.start_diff_panes();
        controller.show_tab(workspace_tab(state.selected_tab));
        controller.refresh();
        controller.reload_all();
        controller.start_watching();
        controller.schedule_auto_fetch();
        controller.show_shortcuts();
        controller.start_clock();
        for view in controller.views() {
            view.start();
        }
        controller.log_first_frame();
        Ok(controller)
    }

    pub fn id(&self) -> Uuid {
        self.workspace.entry.id
    }

    pub fn tab_row(&self) -> RepositoryTabRow {
        let entry = &self.workspace.entry;
        let color = self.workspace.preferences.borrow().color;
        RepositoryTabRow {
            id: entry.id.to_string().into(),
            name: self.workspace.name.borrow().as_str().into(),
            path: entry.path.display().to_string().into(),
            color: color
                .and_then(|color| i32::try_from(color % TAB_COLORS).ok())
                .unwrap_or(-1),
        }
    }

    pub fn entry(&self) -> &RepositoryEntry {
        &self.workspace.entry
    }

    pub fn workspace(&self) -> &Rc<Workspace> {
        &self.workspace
    }

    pub fn toasts(&self) -> &Rc<Toasts> {
        &self.workspace.toasts
    }

    pub fn is_busy(&self) -> bool {
        self.workspace.window.get_task_count() > 0
            || self.workspace.window.get_operation_busy()
            || self.workspace.window.get_dialog_busy()
            || self.settings_state().get_account_busy()
    }

    pub fn accounts_changed(&self) {
        self.pull_requests.accounts_changed();
    }

    pub fn select_tab(self: &Rc<Self>, tab: WorkspaceTab) {
        let left_file = self.files.close();
        if self.workspace.window.get_selected_tab() == tab && !left_file {
            return;
        }
        self.show_tab(tab);
        self.workspace
            .update_window_state(|state| state.selected_tab = repository_tab(tab));
        self.view(tab).on_shown();
    }

    fn handle_commands(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.workspace.on_command(move |command| {
            if let Some(controller) = weak.upgrade() {
                controller.handle_command(command);
            }
        });
    }

    fn handle_command(self: &Rc<Self>, command: Command) {
        match command {
            Command::Reload(kinds) => self.reload_set(kinds),
            Command::SelectTab(tab) => self.select_tab(tab),
            Command::AskIdentity(action) => self.ask_identity(&action),
            Command::ShowFile { target, mode } => self.files.show(target, mode),
            Command::Ref(command) => self.handle_ref_command(command),
            Command::PushBranch(branch) => self.push_branch(branch),
            Command::ShowPullRequest(number) => self.show_pull_request(number),
            Command::ShowWorktree(path) => self.show_worktree(&path),
            Command::PullRequestsChanged => {
                self.refresh();
                self.worktrees
                    .show_pull_requests(self.pull_requests.of_branches());
            }
            Command::ShowCommit(id) => {
                self.select_tab(WorkspaceTab::History);
                self.history.show_commit(id);
            }
        }
    }

    fn show_pull_request(self: &Rc<Self>, number: u64) {
        self.select_tab(WorkspaceTab::PullRequests);
        self.pull_requests.reveal(number);
    }

    fn views(&self) -> [&dyn RepositoryView; 7] {
        [
            &*self.history,
            &*self.changes,
            &*self.worktrees,
            &*self.branches,
            &*self.stashes,
            &*self.files,
            &*self.pull_requests,
        ]
    }

    fn view(&self, tab: WorkspaceTab) -> &dyn RepositoryView {
        match tab {
            WorkspaceTab::History => &*self.history,
            WorkspaceTab::Changes => &*self.changes,
            WorkspaceTab::Worktrees => &*self.worktrees,
            WorkspaceTab::PullRequests => &*self.pull_requests,
            WorkspaceTab::Branches => &*self.branches,
            WorkspaceTab::Stashes => &*self.stashes,
        }
    }

    fn view_of(&self, pane: DiffPaneId) -> &dyn RepositoryView {
        match pane {
            DiffPaneId::History => &*self.history,
            DiffPaneId::Changes => &*self.changes,
            DiffPaneId::Worktrees => &*self.worktrees,
            DiffPaneId::Stash => &*self.stashes,
            DiffPaneId::File => &*self.files,
            DiffPaneId::PullRequest => &*self.pull_requests,
            DiffPaneId::Branch => &*self.branches,
        }
    }

    fn show_tab(&self, tab: WorkspaceTab) {
        self.workspace.window.set_selected_tab(tab);
    }

    pub(super) fn show_shortcuts(&self) {
        self.workspace
            .window
            .set_show_shortcuts(self.workspace.settings().show_shortcuts);
    }

    fn start_clock(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.clock
            .start(TimerMode::Repeated, CLOCK_INTERVAL, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.refresh();
                }
            });
    }

    fn log_first_frame(&self) {
        let opened_at = self.opened_at;
        let repository = self.workspace.entry.display_name.clone();
        Timer::single_shot(Duration::ZERO, move || {
            tracing::info!(
                repository,
                elapsed_ms = opened_at.elapsed().as_millis(),
                "repository window shown"
            );
        });
    }
}

impl WindowController for RepositoryController {
    type Component = RepositoryWindow;

    fn account(&self) -> Option<Uuid> {
        self.workspace.preferences.borrow().account
    }

    fn component(&self) -> &RepositoryWindow {
        &self.workspace.window
    }

    fn settings_state(&self) -> SettingsState<'_> {
        self.workspace.window.global()
    }

    fn apply_theme(&self, theme: ThemeChoice) {
        apply_theme(&self.workspace.window, theme);
        self.history.text_resized();
    }
}

fn workspace_tab(tab: RepositoryTab) -> WorkspaceTab {
    match tab {
        RepositoryTab::History => WorkspaceTab::History,
        RepositoryTab::Changes => WorkspaceTab::Changes,
        RepositoryTab::Worktrees => WorkspaceTab::Worktrees,
        RepositoryTab::PullRequests => WorkspaceTab::PullRequests,
        RepositoryTab::Branches => WorkspaceTab::Branches,
        RepositoryTab::Stashes => WorkspaceTab::Stashes,
    }
}

fn repository_tab(tab: WorkspaceTab) -> RepositoryTab {
    match tab {
        WorkspaceTab::History => RepositoryTab::History,
        WorkspaceTab::Changes => RepositoryTab::Changes,
        WorkspaceTab::Worktrees => RepositoryTab::Worktrees,
        WorkspaceTab::PullRequests => RepositoryTab::PullRequests,
        WorkspaceTab::Branches => RepositoryTab::Branches,
        WorkspaceTab::Stashes => RepositoryTab::Stashes,
    }
}
