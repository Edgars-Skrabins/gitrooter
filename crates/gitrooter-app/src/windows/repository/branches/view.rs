use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use gitrooter_git::{
    Branch, CommitId, CommitSummary, Diff, DiffRequest, DiffTarget, Head, RefComparison, Repository,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::model_index::{count, index};
use crate::relative_time::{now_seconds, relative_time_short};
use crate::requests::{Request, Requests};
use crate::windows::repository::branches::menu::BranchAction;
use crate::windows::repository::diff_panes::{DiffEvent, DiffPane};
use crate::windows::repository::handlers::{handler1, handler2};
use crate::windows::repository::model_sync::sync_model;
use crate::windows::repository::ref_tree::{RefTarget, branch_id, parse_target};
use crate::windows::repository::tags::CHECKOUT as CHECKOUT_TAG;
use crate::windows::repository::{
    Command, ReloadKind, RepositorySnapshot, RepositoryView, Workspace, failure_notice,
};
use crate::{BranchCommitRow, BranchHeaderAction, BranchesViewState, WorkspaceTab};

const COMMIT_LIMIT: usize = 200;
const TREE_SPLITTER: &str = "branches-tree";
const COMMITS_SPLITTER: &str = "branches-commits";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Base {
    name: String,
    target: CommitId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Shown {
    id: String,
    name: String,
    target: CommitId,
    branch: Option<Branch>,
    base: Option<Base>,
}

impl Shown {
    fn find(id: &str, snapshot: &RepositorySnapshot, base: Option<&str>) -> Option<Shown> {
        let branches = snapshot.branches.as_deref().unwrap_or_default();
        let (name, target, branch) = match parse_target(id)? {
            RefTarget::Branch(full_ref) | RefTarget::RemoteBranch(full_ref) => {
                let branch = branches.iter().find(|branch| branch.full_ref == full_ref)?;
                (
                    branch.name.clone(),
                    branch.target.clone(),
                    Some(branch.clone()),
                )
            }
            RefTarget::Tag(name) => {
                let tag = snapshot
                    .tags
                    .iter()
                    .flatten()
                    .find(|tag| tag.name == name)?;
                (tag.name.clone(), tag.target.clone(), None)
            }
            _ => return None,
        };
        let base = base
            .and_then(|base| branches.iter().find(|branch| branch.name == base))
            .filter(|base| base.name != name)
            .map(|base| Base {
                name: base.name.clone(),
                target: base.target.clone(),
            });
        Some(Shown {
            id: id.to_owned(),
            name,
            target,
            branch,
            base,
        })
    }

    fn loads_like(&self, other: &Shown) -> bool {
        self.id == other.id && self.target == other.target && self.base == other.base
    }

    fn place(&self) -> Option<String> {
        let branch = self.branch.as_ref()?;
        if branch.is_head {
            return Some("checked out here".to_owned());
        }
        let folder = branch.worktree_path.as_deref()?.file_name()?;
        Some(format!("open in {}", folder.to_string_lossy()))
    }

    fn actions(&self, head: Option<&Head>, has_remotes: bool) -> Vec<(&'static str, String)> {
        let Some(branch) = &self.branch else {
            return vec![(CHECKOUT_TAG, "Check out".to_owned())];
        };
        if branch.is_head {
            return if has_remotes {
                vec![(BranchAction::Push.id(), "Push…".to_owned())]
            } else {
                Vec::new()
            };
        }
        let checkout = if !branch.is_local {
            (BranchAction::Checkout.id(), "Check out…".to_owned())
        } else if branch.worktree_path.is_some() {
            (BranchAction::ShowWorktree.id(), "Show worktree".to_owned())
        } else {
            (BranchAction::Checkout.id(), "Check out".to_owned())
        };
        let into = match head {
            Some(Head::Branch(name)) => name,
            _ => "HEAD",
        };
        vec![
            checkout,
            (BranchAction::Merge.id(), format!("Merge into {into}…")),
        ]
    }
}

fn summary_text(shown: &Shown, ahead: usize, behind: usize) -> String {
    let position = shown.base.as_ref().map(|base| match (ahead, behind) {
        (0, 0) => format!("same as {}", base.name),
        (ahead, 0) => format!("{ahead} ahead of {}", base.name),
        (0, behind) => format!("{behind} behind {}", base.name),
        (ahead, behind) => format!("{ahead} ahead, {behind} behind {}", base.name),
    });
    position
        .into_iter()
        .chain(shown.place())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn commits_text(count: usize) -> String {
    if count == 1 {
        "1 commit".to_owned()
    } else {
        format!("{count} commits")
    }
}

struct Contents {
    comparison: RefComparison,
    new_only: bool,
}

fn load_contents(repository: &Repository, shown: &Shown) -> gitrooter_git::Result<Contents> {
    let head = shown.target.as_str();
    let base = shown.base.as_ref().map(|base| base.target.as_str());
    let comparison = repository.compare_refs(head, base, COMMIT_LIMIT)?;
    if base.is_some() && comparison.ahead > 0 {
        return Ok(Contents {
            comparison,
            new_only: true,
        });
    }
    let latest = repository.compare_refs(head, None, COMMIT_LIMIT)?;
    Ok(Contents {
        comparison: RefComparison {
            commits: latest.commits,
            ..comparison
        },
        new_only: false,
    })
}

pub struct BranchesView {
    workspace: Rc<Workspace>,
    this: Weak<Self>,
    diff: Rc<DiffPane>,
    selected: RefCell<String>,
    shown: RefCell<Option<Shown>>,
    default_base: RefCell<Option<String>>,
    commits: RefCell<Vec<Option<CommitSummary>>>,
    rows: Rc<VecModel<BranchCommitRow>>,
    stale: Cell<bool>,
    requests: Requests,
    diff_requests: Requests,
}

impl BranchesView {
    pub fn new(workspace: &Rc<Workspace>, diff: Rc<DiffPane>) -> Rc<BranchesView> {
        Rc::new_cyclic(|this| BranchesView {
            workspace: Rc::clone(workspace),
            this: this.clone(),
            diff,
            selected: RefCell::default(),
            shown: RefCell::new(None),
            default_base: RefCell::new(None),
            commits: RefCell::default(),
            rows: Rc::new(VecModel::default()),
            stale: Cell::new(false),
            requests: Requests::default(),
            diff_requests: Requests::default(),
        })
    }

    fn ui(&self, apply: impl FnOnce(&BranchesViewState)) {
        apply(&self.workspace.window.global::<BranchesViewState>());
    }

    fn visible(&self) -> bool {
        self.workspace.window.get_selected_tab() == WorkspaceTab::Branches
    }

    pub fn selected_id(&self) -> String {
        self.selected.borrow().clone()
    }

    pub fn show(&self, id: &str) {
        *self.selected.borrow_mut() = id.to_owned();
        self.refresh();
    }

    fn base_name(&self) -> Option<String> {
        self.workspace
            .window_state()
            .worktree_base_branch
            .or_else(|| self.default_base.borrow().clone())
    }

    fn refresh(&self) {
        if !self.visible() {
            self.stale.set(true);
            return;
        }
        self.stale.set(false);
        let base = self.base_name();
        let found = {
            let snapshot = self.workspace.snapshot();
            let find = |id: &str| Shown::find(id, &snapshot, base.as_deref());
            find(&self.selected.borrow()).or_else(|| {
                let current = snapshot.current_branch()?;
                find(&branch_id(&current.full_ref))
            })
        };
        let Some(found) = found else {
            self.clear();
            return;
        };
        self.selected.borrow_mut().clone_from(&found.id);
        let known = self
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|shown| shown.loads_like(&found));
        self.show_header(&found);
        *self.shown.borrow_mut() = Some(found.clone());
        if !known {
            self.load(found);
        }
    }

    fn clear(&self) {
        self.selected.borrow_mut().clear();
        *self.shown.borrow_mut() = None;
        self.requests.outdate();
        self.diff_requests.outdate();
        self.diff.clear();
        self.ui(|ui| {
            ui.set_selected_id("".into());
            ui.set_name("".into());
        });
    }

    fn show_header(&self, shown: &Shown) {
        let actions: Vec<BranchHeaderAction> = {
            let snapshot = self.workspace.snapshot();
            let head = snapshot.info.as_ref().map(|info| &info.head);
            let has_remotes = snapshot
                .remotes
                .as_ref()
                .is_some_and(|remotes| !remotes.is_empty());
            shown
                .actions(head, has_remotes)
                .into_iter()
                .map(|(id, text)| BranchHeaderAction {
                    id: id.into(),
                    text: text.into(),
                })
                .collect()
        };
        self.ui(|ui| {
            ui.set_selected_id(shown.id.as_str().into());
            ui.set_name(shown.name.as_str().into());
            ui.set_actions(ModelRc::new(VecModel::from(actions)));
        });
    }

    fn load(&self, shown: Shown) {
        let request = self.requests.start();
        self.diff_requests.outdate();
        self.diff.clear();
        self.diff.set_loading(true);
        self.rows.set_vec(Vec::new());
        self.ui(|ui| {
            ui.set_summary(shown.place().unwrap_or_default().into());
            ui.set_commits_title("Commits".into());
            ui.set_diff_title("".into());
            ui.set_error("".into());
        });
        let repository = Arc::clone(&self.workspace.repository);
        let weak = self.this.clone();
        self.workspace.spawn(
            move || {
                let contents = load_contents(&repository, &shown);
                (shown, contents)
            },
            move |(shown, contents)| {
                if let Some(view) = weak.upgrade()
                    && request.is_latest()
                {
                    view.loaded(&shown, contents);
                }
            },
        );
    }

    fn loaded(&self, shown: &Shown, contents: gitrooter_git::Result<Contents>) {
        let Contents {
            comparison,
            new_only,
        } = match contents {
            Ok(contents) => contents,
            Err(error) => {
                tracing::warn!(%error, "could not load the branch");
                self.diff.set_loading(false);
                let message = failure_notice("Branch", &error).message;
                self.ui(|ui| ui.set_error(message.into()));
                return;
            }
        };
        let now = now_seconds();
        let summary = summary_text(shown, comparison.ahead, comparison.behind);
        let commits = commits_text(comparison.ahead);
        let title = match &shown.base {
            Some(base) if new_only => format!("{commits} not in {}", base.name),
            _ => "Latest commits".to_owned(),
        };
        let everything = new_only.then(|| BranchCommitRow {
            id: SharedString::default(),
            subject: "All changes".into(),
            detail: commits.into(),
        });
        let rows = comparison.commits.iter().map(|commit| BranchCommitRow {
            id: commit.id.as_str().into(),
            subject: commit.subject.as_str().into(),
            detail: format!(
                "{} · {}",
                commit.author_name,
                relative_time_short(now, commit.author_time.seconds)
            )
            .into(),
        });
        sync_model(&self.rows, everything.into_iter().chain(rows).collect());
        *self.commits.borrow_mut() = new_only
            .then_some(None)
            .into_iter()
            .chain(comparison.commits.into_iter().map(Some))
            .collect();
        self.ui(|ui| {
            ui.set_summary(summary.into());
            ui.set_commits_title(title.into());
        });
        self.select_commit(0);
    }

    fn select_commit(&self, position: usize) {
        let Some(commit) = self.commits.borrow().get(position).cloned() else {
            self.diff.set_loading(false);
            return;
        };
        let title = match (&commit, self.shown.borrow().as_ref()) {
            (Some(commit), _) => format!("{} {}", commit.short_id, commit.subject),
            (
                None,
                Some(Shown {
                    base: Some(base), ..
                }),
            ) => {
                format!("All changes since {}", base.name)
            }
            (None, _) => String::new(),
        };
        self.ui(|ui| {
            ui.set_selected_commit(count(position));
            ui.set_diff_title(title.into());
        });
        self.diff.scroll_to(0.0, 0.0);
        self.load_diff();
    }

    fn diff_target(&self) -> Option<DiffTarget> {
        let selected = index(
            self.workspace
                .window
                .global::<BranchesViewState>()
                .get_selected_commit(),
        );
        match self.commits.borrow().get(selected)? {
            Some(commit) => Some(DiffTarget::Commit(commit.id.clone())),
            None => {
                let shown = self.shown.borrow();
                let shown = shown.as_ref()?;
                Some(DiffTarget::Range {
                    base: shown.base.as_ref()?.target.as_str().to_owned(),
                    head: shown.target.as_str().to_owned(),
                })
            }
        }
    }

    fn load_diff(&self) {
        let Some(target) = self.diff_target() else {
            return;
        };
        let wanted = DiffRequest {
            context_lines: self.diff.context_lines(),
            ignore_whitespace: self.diff.ignore_whitespace(),
            ..DiffRequest::new(target)
        };
        self.diff.set_loading(true);
        let request = self.diff_requests.start();
        let repository = Arc::clone(&self.workspace.repository);
        let weak = self.this.clone();
        self.workspace.spawn(
            move || repository.diff(&wanted),
            move |result| {
                if let Some(view) = weak.upgrade() {
                    view.diff_loaded(&request, result);
                }
            },
        );
    }

    fn diff_loaded(&self, request: &Request, result: gitrooter_git::Result<Diff>) {
        if !request.is_latest() {
            return;
        }
        match result {
            Ok(diff) => {
                self.diff
                    .set_empty("No changes", "There are no file changes to show.");
                self.diff.show(diff);
            }
            Err(error) => {
                tracing::warn!(%error, "could not load the diff of a branch");
                self.diff.clear();
                self.diff.set_loading(false);
                let message = failure_notice("Diff", &error).message;
                self.diff.set_empty("Could not load the diff", &message);
            }
        }
    }

    fn resolve_default_base(&self) {
        let repository = Arc::clone(&self.workspace.repository);
        let weak = self.this.clone();
        self.workspace.spawn(
            move || repository.default_branch(),
            move |result| {
                let Some(view) = weak.upgrade() else {
                    return;
                };
                match result {
                    Ok(default) => *view.default_base.borrow_mut() = default,
                    Err(error) => tracing::warn!(%error, "could not resolve the default branch"),
                }
                view.refresh();
            },
        );
    }

    fn selected_commit_id(&self) -> Option<CommitId> {
        match self.diff_target()? {
            DiffTarget::Commit(id) => Some(id),
            _ => Some(self.shown.borrow().as_ref()?.target.clone()),
        }
    }
}

impl RepositoryView for BranchesView {
    fn start(&self) {
        let ui = self.workspace.window.global::<BranchesViewState>();
        ui.set_commits(ModelRc::from(Rc::clone(&self.rows)));
        if let Some(width) = self.workspace.splitter(TREE_SPLITTER) {
            ui.set_tree_width(width);
        }
        if let Some(width) = self.workspace.splitter(COMMITS_SPLITTER) {
            ui.set_commits_width(width);
        }
        ui.on_commit_selected(handler1(&self.this, |view, position: i32| {
            view.select_commit(index(position));
        }));
        ui.on_commit_activated(handler1(&self.this, |view, position: i32| {
            let commit = view.commits.borrow().get(index(position)).cloned();
            if let Some(Some(commit)) = commit {
                view.workspace.request(Command::ShowCommit(commit.id));
            }
        }));
        ui.on_pane_resized(handler2(
            &self.this,
            |view, key: SharedString, size: f32| {
                view.workspace.save_splitter(&key, size);
            },
        ));
        self.resolve_default_base();
    }

    fn on_shown(&self) {
        if self.stale.get() || self.shown.borrow().is_none() {
            self.refresh();
        }
    }

    fn on_reloaded(&self, kind: ReloadKind) {
        if matches!(
            kind,
            ReloadKind::Info | ReloadKind::Branches | ReloadKind::Tags | ReloadKind::Remotes
        ) {
            self.refresh();
        }
    }

    fn on_diff(&self, event: DiffEvent) {
        let work_dir = self.workspace.work_dir();
        match event {
            DiffEvent::OpenFile(file) => {
                self.workspace
                    .open_diff_file(&work_dir, self.diff.file_path(file));
            }
            DiffEvent::ShowHistory(file) => {
                self.workspace.show_file_history(
                    &work_dir,
                    self.selected_commit_id(),
                    self.diff.file_path(file),
                );
            }
            DiffEvent::OptionsChanged => self.load_diff(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::windows::repository::sync_target::fixtures::{branch, remote_branch};

    use super::*;

    fn snapshot() -> RepositorySnapshot {
        let mut feature = branch("feature", None);
        feature.is_head = false;
        feature.worktree_path = Some(PathBuf::from("/w/agent-04"));
        RepositorySnapshot {
            branches: Some(vec![
                branch("main", None),
                feature,
                remote_branch("origin/x"),
            ]),
            ..RepositorySnapshot::default()
        }
    }

    #[test]
    fn a_branch_is_compared_with_the_base_but_never_with_itself() {
        let snapshot = snapshot();
        let feature = Shown::find("branch:refs/heads/feature", &snapshot, Some("main")).unwrap();
        assert_eq!(feature.base.as_ref().unwrap().name, "main");
        assert_eq!(
            summary_text(&feature, 1, 3),
            "1 ahead, 3 behind main · open in agent-04"
        );
        assert_eq!(
            summary_text(&feature, 0, 0),
            "same as main · open in agent-04"
        );
        let main = Shown::find("branch:refs/heads/main", &snapshot, Some("main")).unwrap();
        assert_eq!(main.base, None);
        assert_eq!(Shown::find("branch:refs/heads/gone", &snapshot, None), None);
        assert_eq!(Shown::find("folder:branches:x", &snapshot, None), None);
    }

    #[test]
    fn the_header_offers_what_fits_the_branch() {
        let snapshot = snapshot();
        let head = Head::Branch("main".to_owned());
        let ids = |id: &str| {
            Shown::find(id, &snapshot, None)
                .unwrap()
                .actions(Some(&head), true)
                .into_iter()
                .map(|(id, _)| id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids("branch:refs/heads/feature"),
            ["branch.show-worktree", "branch.merge"]
        );
        assert_eq!(
            ids("remote-branch:refs/remotes/origin/x"),
            ["branch.checkout", "branch.merge"]
        );
    }
}
