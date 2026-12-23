mod bindings;
mod details;
mod diff;
#[cfg(test)]
mod fixtures;
mod listing;
mod local;
mod related;
mod rows;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gitrooter_git::{Branch, CancelFlag, DiffTarget};
use gitrooter_github::{PullRequest, PullRequestDetails, RepositoryName};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, VecModel};
use uuid::Uuid;

use crate::model_index::count;
use crate::path_display::folder_name;
use crate::relative_time::now_seconds;
use crate::requests::Requests;
use crate::windows::repository::diff_panes::{DiffEvent, DiffPane};
use crate::windows::repository::model_sync::sync_model;
use crate::windows::repository::pull_requests::listing::Listing;
use crate::windows::repository::pull_requests::local::{
    GitHubRemote, LocalBranch, PublishedBranch, github_remotes, local_branches,
};
use crate::windows::repository::pull_requests::rows::{
    matches, number_view, request_item, state_label, state_tone,
};
use crate::windows::repository::reload::ReloadKind;
use crate::windows::repository::{Command, RepositoryView, Workspace};
use crate::{
    CheckItem, CommentItem, FileCommitItem, PullRequestItem, PullRequestListStatus,
    PullRequestScope, PullRequestTab, PullRequestsViewState, RelatedPullRequestItem, ReviewerItem,
    Tone, WorkspaceTab,
};

const LIST_SPLITTER: &str = "pull-requests";
const COMMITS_SPLITTER: &str = "pull-requests.commits";
const COMMITS_ABOVE_SPLITTER: &str = "pull-requests.commits-above";
const STALE_AFTER: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, PartialEq)]
pub struct BranchPullRequest {
    pub number: u64,
    pub title: String,
    pub state: &'static str,
    pub tone: Tone,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Published {
    branches: Vec<(String, Vec<PublishedBranch>)>,
    remote_branches: Vec<(String, String)>,
}

pub struct PullRequestsView {
    workspace: Rc<Workspace>,
    this: Weak<Self>,
    diff: Rc<DiffPane>,
    remotes: RefCell<Option<Vec<GitHubRemote>>>,
    chosen: RefCell<Option<RepositoryName>>,
    branches: RefCell<Vec<LocalBranch>>,
    of_branches: RefCell<HashMap<String, BranchPullRequest>>,
    published: RefCell<Published>,
    default_branch: RefCell<Option<String>>,
    open: Listing,
    local: Listing,
    closed: Listing,
    signed_out: Cell<bool>,
    account: Cell<Option<Uuid>>,
    compare_all: Cell<bool>,
    refreshed_at: Cell<Option<Instant>>,
    scope: Cell<PullRequestScope>,
    filter: RefCell<String>,
    selected: Cell<Option<u64>>,
    details: RefCell<Option<PullRequestDetails>>,
    details_requests: Requests,
    details_timer: Timer,
    merge_asked_again: Cell<bool>,
    tab: Cell<PullRequestTab>,
    all_checks: Cell<bool>,
    selected_commit: RefCell<Option<String>>,
    shown_diff: RefCell<Option<DiffTarget>>,
    diff_requests: Requests,
    diff_cancel: RefCell<CancelFlag>,
    rows: Rc<VecModel<PullRequestItem>>,
    reviewers: Rc<VecModel<ReviewerItem>>,
    checks: Rc<VecModel<CheckItem>>,
    related: Rc<VecModel<RelatedPullRequestItem>>,
    comments: Rc<VecModel<CommentItem>>,
    commits: Rc<VecModel<FileCommitItem>>,
}

impl BranchPullRequest {
    pub fn shown(&self) -> i32 {
        number_view(self.number)
    }
}

impl PullRequestsView {
    pub fn new(workspace: &Rc<Workspace>, diff: Rc<DiffPane>) -> Rc<PullRequestsView> {
        Rc::new_cyclic(|this| PullRequestsView {
            workspace: Rc::clone(workspace),
            this: this.clone(),
            diff,
            remotes: RefCell::new(None),
            chosen: RefCell::new(None),
            branches: RefCell::new(Vec::new()),
            of_branches: RefCell::new(HashMap::new()),
            published: RefCell::new(Published::default()),
            default_branch: RefCell::new(None),
            open: Listing::default(),
            local: Listing::default(),
            closed: Listing::default(),
            signed_out: Cell::new(false),
            account: Cell::new(usable_account(workspace)),
            compare_all: Cell::new(false),
            refreshed_at: Cell::new(None),
            scope: Cell::new(PullRequestScope::Open),
            filter: RefCell::new(String::new()),
            selected: Cell::new(None),
            details: RefCell::new(None),
            details_requests: Requests::default(),
            details_timer: Timer::default(),
            merge_asked_again: Cell::new(false),
            tab: Cell::new(PullRequestTab::Overview),
            all_checks: Cell::new(false),
            selected_commit: RefCell::new(None),
            shown_diff: RefCell::new(None),
            diff_requests: Requests::default(),
            diff_cancel: RefCell::new(CancelFlag::new()),
            rows: Rc::new(VecModel::default()),
            reviewers: Rc::new(VecModel::default()),
            checks: Rc::new(VecModel::default()),
            related: Rc::new(VecModel::default()),
            comments: Rc::new(VecModel::default()),
            commits: Rc::new(VecModel::default()),
        })
    }

    pub fn of_branch(&self, name: &str) -> Option<BranchPullRequest> {
        self.of_branches.borrow().get(name).cloned()
    }

    pub fn of_branches(&self) -> HashMap<String, BranchPullRequest> {
        self.of_branches.borrow().clone()
    }

    pub fn branch_numbers(&self) -> HashMap<String, u64> {
        self.of_branches
            .borrow()
            .iter()
            .map(|(name, pull_request)| (name.clone(), pull_request.number))
            .collect()
    }

    fn find_branch_pull_requests(&self) {
        let all = self.all();
        let found = self
            .branches
            .borrow()
            .iter()
            .filter_map(|branch| {
                let pull_request = branch.main_pull_request(all.iter().map(Rc::as_ref))?;
                let found = BranchPullRequest {
                    number: pull_request.number,
                    title: pull_request.title.clone(),
                    state: state_label(pull_request),
                    tone: state_tone(pull_request),
                };
                Some((branch.name.clone(), found))
            })
            .collect();
        *self.of_branches.borrow_mut() = found;
    }

    pub fn open_count(&self) -> usize {
        self.open.total()
    }

    fn ui(&self, apply: impl FnOnce(&PullRequestsViewState)) {
        apply(&self.workspace.window.global::<PullRequestsViewState>());
    }

    fn visible(&self) -> bool {
        self.workspace.window.get_selected_tab() == WorkspaceTab::PullRequests
    }

    fn remote(&self) -> Option<GitHubRemote> {
        let chosen = self.chosen.borrow();
        let remotes = self.remotes.borrow();
        let remotes = remotes.as_ref()?;
        remotes
            .iter()
            .find(|remote| Some(&remote.repository) == chosen.as_ref())
            .or_else(|| remotes.first())
            .cloned()
    }

    fn all(&self) -> Vec<Rc<PullRequest>> {
        let mut seen = HashSet::new();
        [&self.open, &self.local, &self.closed]
            .into_iter()
            .flat_map(Listing::pull_requests)
            .filter(|pull_request| seen.insert(pull_request.number))
            .collect()
    }

    fn find(&self, number: u64) -> Option<Rc<PullRequest>> {
        self.all()
            .into_iter()
            .find(|pull_request| pull_request.number == number)
    }

    fn local_branch_of(&self, pull_request: &PullRequest) -> Option<LocalBranch> {
        self.branches
            .borrow()
            .iter()
            .find(|branch| branch.has(pull_request))
            .cloned()
    }

    fn worktree_of(&self, pull_request: &PullRequest) -> Option<PathBuf> {
        self.branches
            .borrow()
            .iter()
            .find(|branch| branch.has(pull_request))
            .and_then(|branch| branch.worktree.clone())
    }

    fn worktree_name(&self, pull_request: &PullRequest) -> String {
        self.worktree_of(pull_request)
            .map(|path| folder_name(&path))
            .unwrap_or_default()
    }

    fn repository_changed(&self) {
        let snapshot = self.workspace.snapshot();
        let (Some(branches), Some(remotes)) = (&snapshot.branches, &snapshot.remotes) else {
            return;
        };
        let found = github_remotes(remotes);
        *self.branches.borrow_mut() = local_branches(branches, remotes);
        let published = published(&self.branches.borrow(), branches);
        drop(snapshot);
        let new_remotes = self.remotes.borrow().as_ref() != Some(&found);
        *self.remotes.borrow_mut() = Some(found);
        let new_branches = *self.published.borrow() != published;
        *self.published.borrow_mut() = published;
        if new_remotes {
            self.forget();
            self.show_repositories();
        }
        if new_remotes || new_branches {
            self.refresh();
        } else {
            self.render();
        }
    }

    fn show_repositories(&self) {
        let chosen = self.remote();
        let remotes = self.remotes.borrow();
        let remotes = remotes.as_deref().unwrap_or_default();
        let names: Vec<SharedString> = remotes
            .iter()
            .map(|remote| remote.repository.to_string().into())
            .collect();
        let index = remotes
            .iter()
            .position(|remote| Some(remote) == chosen.as_ref())
            .unwrap_or_default();
        self.ui(|ui| {
            ui.set_repositories(ModelRc::new(VecModel::from(names)));
            ui.set_repository_index(count(index));
        });
    }

    fn choose_repository(&self, index: usize) {
        let chosen = self
            .remotes
            .borrow()
            .as_ref()
            .and_then(|remotes| remotes.get(index))
            .map(|remote| remote.repository.clone());
        *self.chosen.borrow_mut() = chosen;
        self.forget();
        self.show_repositories();
        self.refresh();
    }

    pub fn accounts_changed(&self) {
        let account = usable_account(&self.workspace);
        if self.account.replace(account) != account {
            self.forget();
            self.refresh();
        }
    }

    fn forget(&self) {
        for listing in [&self.open, &self.local, &self.closed] {
            listing.clear();
        }
        *self.default_branch.borrow_mut() = None;
        self.compare_all.set(false);
        self.clear_selection();
    }

    fn listing(&self, scope: PullRequestScope) -> &Listing {
        match scope {
            PullRequestScope::Open => &self.open,
            PullRequestScope::Local => &self.local,
            PullRequestScope::Closed => &self.closed,
        }
    }

    fn shown(&self) -> Vec<Rc<PullRequest>> {
        match self.scope.get() {
            PullRequestScope::Local => {
                let mut local = self.all();
                let branches = self.branches.borrow();
                local.retain(|pull_request| branches.iter().any(|branch| branch.has(pull_request)));
                local.sort_by_key(|pull_request| std::cmp::Reverse(pull_request.updated_at));
                local
            }
            scope => self.listing(scope).pull_requests(),
        }
    }

    fn status(&self) -> PullRequestListStatus {
        let listing = self.listing(self.scope.get());
        if self.remotes.borrow().is_none() {
            PullRequestListStatus::Loading
        } else if self.remote().is_none() {
            PullRequestListStatus::NoRepository
        } else if self.signed_out.get() {
            PullRequestListStatus::SignedOut
        } else if listing.is_loaded() {
            PullRequestListStatus::Loaded
        } else if listing.error().is_empty() {
            PullRequestListStatus::Loading
        } else {
            PullRequestListStatus::Failed
        }
    }

    fn refresh_position(&self) {
        let position = self.selected_position();
        self.ui(|ui| ui.set_selected_index(position.map_or(-1, count)));
    }

    fn render(&self) {
        let shown = self.shown();
        let scope = self.scope.get();
        let listing = self.listing(scope);
        let total = if scope == PullRequestScope::Local {
            shown.len()
        } else {
            listing.total()
        };
        let now = now_seconds();
        let filter = self.filter.borrow().trim().to_lowercase();
        let rows: Vec<PullRequestItem> = shown
            .iter()
            .filter(|pull_request| matches(pull_request, &filter))
            .map(|pull_request| request_item(pull_request, &self.worktree_name(pull_request), now))
            .collect();
        sync_model(&self.rows, rows);
        self.refresh_position();
        let error = listing.error();
        let notice = if listing.is_loaded() && !error.is_empty() {
            format!("Not up to date: {error}")
        } else {
            String::new()
        };
        self.ui(|ui| {
            ui.set_status(self.status());
            ui.set_list_error(error.into());
            ui.set_list_notice(notice.into());
            ui.set_total(count(total));
            ui.set_has_more(scope != PullRequestScope::Local && listing.has_more());
            ui.set_more_loading(listing.is_loading_more());
            ui.set_refreshing(
                [&self.open, &self.local, &self.closed]
                    .into_iter()
                    .any(Listing::is_loading),
            );
            ui.set_scope(scope);
        });
        self.render_details();
        self.find_branch_pull_requests();
        self.workspace.request(Command::PullRequestsChanged);
    }

    fn select_scope(&self, scope: PullRequestScope) {
        self.scope.set(scope);
        if scope == PullRequestScope::Closed && !self.closed.is_loaded() {
            self.load(PullRequestScope::Closed);
        }
        self.render();
    }

    fn show_more(&self) {
        self.load_more(self.scope.get());
        self.render();
    }

    fn set_filter(&self, filter: &str) {
        *self.filter.borrow_mut() = filter.to_owned();
        self.render();
    }

    fn refresh_if_stale(&self) {
        let stale = self
            .refreshed_at
            .get()
            .is_none_or(|at| at.elapsed() > STALE_AFTER);
        if self.signed_out.get() || (stale && self.visible()) {
            self.refresh();
        }
    }
}

fn usable_account(workspace: &Workspace) -> Option<Uuid> {
    let account = workspace
        .accounts
        .token_account(workspace.preferences.borrow().account)?;
    (!account.refused).then_some(account.id)
}

fn published(local: &[LocalBranch], branches: &[Branch]) -> Published {
    let mut remote_branches: Vec<(String, String)> = branches
        .iter()
        .filter(|branch| !branch.is_local)
        .map(|branch| (branch.name.clone(), branch.target.to_string()))
        .collect();
    remote_branches.sort();
    let mut names: Vec<(String, Vec<PublishedBranch>)> = local
        .iter()
        .map(|branch| (branch.name.clone(), branch.published.clone()))
        .collect();
    names.sort_by(|left, right| left.0.cmp(&right.0));
    Published {
        branches: names,
        remote_branches,
    }
}

impl RepositoryView for PullRequestsView {
    fn start(&self) {
        let splitters = self.workspace.window_state().splitter_positions;
        self.ui(|ui| {
            ui.set_rows(ModelRc::from(Rc::clone(&self.rows)));
            ui.set_reviewers(ModelRc::from(Rc::clone(&self.reviewers)));
            ui.set_checks(ModelRc::from(Rc::clone(&self.checks)));
            ui.set_related(ModelRc::from(Rc::clone(&self.related)));
            ui.set_comments(ModelRc::from(Rc::clone(&self.comments)));
            ui.set_commits(ModelRc::from(Rc::clone(&self.commits)));
            if let Some(width) = splitters.get(LIST_SPLITTER) {
                ui.set_list_width(*width);
            }
            if let Some(width) = splitters.get(COMMITS_SPLITTER) {
                ui.set_commits_width(*width);
            }
            if let Some(height) = splitters.get(COMMITS_ABOVE_SPLITTER) {
                ui.set_commits_height(*height);
            }
        });
        self.bind();
    }

    fn on_shown(&self) {
        self.refresh_if_stale();
    }

    fn on_focus(&self) {
        self.refresh_if_stale();
    }

    fn on_reloaded(&self, kind: ReloadKind) {
        if matches!(kind, ReloadKind::Branches | ReloadKind::Remotes) {
            self.repository_changed();
        }
    }

    fn on_diff(&self, event: DiffEvent) {
        match event {
            DiffEvent::OptionsChanged => self.load_diff(),
            DiffEvent::OpenFile(file) => self.open_diff_file(file),
            DiffEvent::ShowHistory(file) => self.show_file_history(file),
            _ => {}
        }
    }
}
