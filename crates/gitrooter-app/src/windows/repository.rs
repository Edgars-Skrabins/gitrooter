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
mod pull_requests;
mod reload;
mod reloading;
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
#[cfg(test)]
mod view_tests;
mod watching;
mod workspace;
mod worktrees;

use std::rc::Rc;
use std::time::{Duration, Instant};

use gitrooter_store::{RepositoryEntry, RepositoryTab};
use slint::{ComponentHandle, Timer};
use uuid::Uuid;

use crate::app_context::{AppContext, OpenedRepository};
use crate::theme::{ThemeChoice, apply_theme};
use crate::windows::WindowController;
use crate::windows::repository::branches::BranchDialogs;
use crate::windows::repository::diff_panes::DiffPanes;
use crate::windows::repository::fetching::AutoFetch;
use crate::windows::repository::files::FilesView;
use crate::windows::repository::identity::IdentityQuestion;
use crate::windows::repository::live_refresh::LiveRefresh;
use crate::windows::repository::pull_requests::PullRequestsView;
use crate::windows::repository::reload::Reloads;
use crate::windows::repository::remotes::RemotesState;
use crate::windows::repository::sidebar_panel::SidebarPanel;
use crate::windows::repository::stashes::StashesView;
use crate::windows::repository::sync::SyncDialogs;
use crate::windows::toasts::Toasts;
use crate::{DiffPaneId, RepositoryWindow, SettingsState, WorkspaceTab};

pub use branches::{CheckoutTarget, StartPoint};
pub use changes::ChangesView;
pub use git_action::{FailureNotice, GitActionContext, failure_notice};
pub use history::HistoryView;
pub use reload::{ReloadKind, ReloadSet};
pub use sidebar::SidebarTarget;
pub use snapshot::RepositorySnapshot;
pub use sync_target::PushTarget;
pub use view::RepositoryView;
pub use workspace::{Command, Confirmation, RefCommand, Workspace};
pub use worktrees::WorktreesView;

const RELOAD: &str = "Refresh";

pub struct RepositoryController {
    workspace: Rc<Workspace>,
    reloads: Reloads,
    sidebar: SidebarPanel,
    live: LiveRefresh,
    auto_fetch: AutoFetch,
    opened_at: Instant,
    diff_panes: DiffPanes,
    history: Rc<HistoryView>,
    changes: Rc<ChangesView>,
    worktrees: Rc<WorktreesView>,
    branch_dialogs: BranchDialogs,
    sync_dialogs: SyncDialogs,
    stashes: Rc<StashesView>,
    files: Rc<FilesView>,
    pull_requests: Rc<PullRequestsView>,
    remotes: RemotesState,
    identity: IdentityQuestion,
}

impl RepositoryController {
    pub fn new(context: &Rc<AppContext>, opened: OpenedRepository) -> anyhow::Result<Rc<Self>> {
        let opened_at = Instant::now();
        let workspace = Workspace::new(context, opened)?;
        let state = workspace.window_state();
        if let Some(width) = state.sidebar_width {
            workspace.window.set_sidebar_width(width);
        }
        let diff_panes = DiffPanes::new();
        let controller = Rc::new(Self {
            reloads: Reloads::default(),
            sidebar: SidebarPanel::default(),
            live: LiveRefresh::default(),
            auto_fetch: AutoFetch::default(),
            opened_at,
            history: HistoryView::new(&workspace, diff_panes.get(DiffPaneId::History)),
            changes: ChangesView::new(&workspace, diff_panes.get(DiffPaneId::Changes)),
            worktrees: WorktreesView::new(&workspace, diff_panes.get(DiffPaneId::Worktrees)),
            branch_dialogs: BranchDialogs::default(),
            sync_dialogs: SyncDialogs::default(),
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
            .set_sidebar_rows(controller.sidebar.rows());
        controller.handle_commands();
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
        self.workspace.entry.id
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
        let left_stash = self.stashes.close();
        if self.workspace.window.get_selected_tab() == tab && !left_stash && !left_file {
            self.workspace
                .window
                .set_sidebar_selected_id(view_id(tab).into());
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
            Command::CloseFile => {
                self.files.close();
            }
            Command::ReturnToTab => {
                let tab = self.workspace.window.get_selected_tab();
                self.show_tab(tab);
                self.view(tab).on_shown();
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

    fn views(&self) -> [&dyn RepositoryView; 6] {
        [
            &*self.history,
            &*self.changes,
            &*self.worktrees,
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
        }
    }

    fn show_tab(&self, tab: WorkspaceTab) {
        self.workspace.window.set_selected_tab(tab);
        self.workspace
            .window
            .set_sidebar_selected_id(view_id(tab).into());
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
