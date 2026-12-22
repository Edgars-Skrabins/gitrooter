use std::rc::Rc;
use std::time::{Duration, Instant};

use gitrooter_git::{
    BRANCH_PREFIX, CommitId, CommitSummary, GraphRow, HeadState, REMOTE_PREFIX, RefKind, RefLabel,
    ResetMode, TAG_PREFIX,
};
use slint::Model;

use crate::windows::repository::branches::head_name;
use crate::windows::repository::history::rows::history_ref;
use crate::windows::repository::history::{HistoryView, index, state_of};
use crate::windows::repository::sync_target::default_remote;
use crate::windows::repository::tags::TagAction;
use crate::windows::repository::{CheckoutTarget, Confirmation, RepositoryController, StartPoint};

const DOUBLE_CLICK: Duration = Duration::from_millis(500);
const CHANGES_HEAD: [&str; 5] = [
    "cherry-pick",
    "revert",
    "reset-soft",
    "reset-mixed",
    "reset-hard",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RefClick {
    commit: CommitId,
    name: String,
    at: Instant,
}

impl HistoryView {
    pub(super) fn commit_context(&self, controller: &Rc<RepositoryController>, row: i32) {
        let position = index(row);
        let commit = self.rows.commit(position);
        if let Some(view) = commit.as_ref().and_then(|_| self.rows.row_data(position)) {
            state_of(controller).set_menu_row(view);
        }
        let mut state = self.state.borrow_mut();
        state.menu_commit = commit;
        state.menu_head = controller.workspace.snapshot().head_state();
    }

    pub(super) fn ref_context(&self, controller: &Rc<RepositoryController>, row: i32, label: i32) {
        let position = index(row);
        let target = self
            .rows
            .visible_ref(position, index(label))
            .zip(self.rows.commit(position));
        if let Some((label, _)) = &target {
            state_of(controller).set_menu_ref(history_ref(label));
        }
        self.state.borrow_mut().menu_ref = target;
    }

    pub(super) fn ref_clicked(&self, controller: &Rc<RepositoryController>, row: i32, label: i32) {
        let position = index(row);
        let (Some(label), Some(row)) = (
            self.rows.visible_ref(position, index(label)),
            self.rows.commit(position),
        ) else {
            return;
        };
        let click = RefClick {
            commit: row.commit.id.clone(),
            name: label.name.clone(),
            at: Instant::now(),
        };
        let repeated = {
            let mut state = self.state.borrow_mut();
            let repeated = is_double_click(state.ref_click.as_ref(), &click);
            state.ref_click = (!repeated).then_some(click);
            repeated
        };
        if !repeated
            || label.is_head
            || !matches!(label.kind, RefKind::LocalBranch | RefKind::RemoteBranch)
        {
            return;
        }
        self.checkout_ref(controller, &label, &row);
    }

    pub(super) fn commit_action(&self, controller: &Rc<RepositoryController>, action: &str) {
        let Some(row) = self.state.borrow().menu_commit.clone() else {
            return;
        };
        let id = row.commit.id.clone();
        let short = row.commit.short_id.clone();
        if CHANGES_HEAD.contains(&action) {
            let head = self.state.borrow().menu_head.clone();
            let Some(head) = head.or_else(|| controller.workspace.expected_head()) else {
                return;
            };
            match merge_question(action, &row.commit) {
                Some(question) => {
                    let action = action.to_owned();
                    controller.ask(question, move |controller| {
                        change_head(controller, &action, id, short, head);
                    });
                }
                None => change_head(controller, action, id, short, head),
            }
            return;
        }
        match action {
            "checkout" => controller.checkout(CheckoutTarget::Commit { id, label: short }),
            "branch" => controller
                .open_create_branch_at(Some(StartPoint::commit(&id, &row.commit.subject)), ""),
            "tag" => controller.open_create_tag(Some(id)),
            other => tracing::debug!(action = other, "unknown commit action"),
        }
    }

    pub(super) fn ref_action(&self, controller: &Rc<RepositoryController>, action: &str) {
        let Some((label, row)) = self.state.borrow().menu_ref.clone() else {
            return;
        };
        let name = label.name.clone();
        match action {
            "checkout" => self.checkout_ref(controller, &label, &row),
            "merge" => controller.open_merge(&full_ref(&label)),
            "rebase" => controller.open_rebase(&full_ref(&label)),
            "push" if label.kind == RefKind::LocalBranch => controller.open_push(Some(&name)),
            "push" if label.kind == RefKind::Tag => push_tag(controller, &name, &row.commit.id),
            "delete" => match label.kind {
                RefKind::LocalBranch => controller.open_delete_branch(&name),
                RefKind::RemoteBranch => {
                    controller.delete_from_remote(&name, row.commit.id.clone());
                }
                RefKind::Tag => {
                    controller.tag_command(Some((&name, &row.commit.id)), TagAction::Delete);
                }
                RefKind::Head => {}
            },
            other => tracing::debug!(action = other, "unknown ref action"),
        }
    }

    fn checkout_ref(
        &self,
        controller: &Rc<RepositoryController>,
        label: &RefLabel,
        row: &GraphRow,
    ) {
        let name = label.name.clone();
        match label.kind {
            RefKind::LocalBranch => controller.checkout(CheckoutTarget::Branch(name)),
            RefKind::RemoteBranch => controller.checkout_remote(&name),
            RefKind::Tag => controller.checkout(CheckoutTarget::Commit {
                id: row.commit.id.clone(),
                label: name,
            }),
            RefKind::Head => {}
        }
    }
}

fn merge_question(action: &str, commit: &CommitSummary) -> Option<Confirmation> {
    let [first, _, ..] = commit.parents.as_slice() else {
        return None;
    };
    let (merge, first) = (&commit.short_id, first.short());
    let (title, message, confirm_text) = match action {
        "cherry-pick" => (
            format!("Cherry-pick the merge {merge}?"),
            format!(
                "{merge} is a merge commit. Everything it changed compared with its first parent {first} is applied to the current branch as one commit."
            ),
            "Cherry-pick",
        ),
        "revert" => (
            format!("Revert the merge {merge}?"),
            format!(
                "{merge} is a merge commit. Everything it changed compared with its first parent {first} is undone in a new commit. Merging the same commits again later does not bring those changes back."
            ),
            "Revert",
        ),
        _ => return None,
    };
    Some(Confirmation {
        title,
        message,
        confirm_text: confirm_text.to_owned(),
        danger: false,
    })
}

fn change_head(
    controller: &Rc<RepositoryController>,
    action: &str,
    id: CommitId,
    short: String,
    head: HeadState,
) {
    match action {
        "cherry-pick" => controller.run_git_action_then(
            "Cherry-pick",
            move |context| {
                let repository = context.repository();
                repository.expect_head(&head)?;
                repository.cherry_pick(&[id])
            },
            move |controller, result| {
                if result.is_ok() {
                    controller.workspace.toasts.success(
                        "Cherry-picked",
                        &format!("{short} was applied to the current branch."),
                    );
                }
            },
        ),
        "revert" => controller.run_git_action_then(
            "Revert",
            move |context| {
                let repository = context.repository();
                repository.expect_head(&head)?;
                repository.revert(&id)
            },
            move |controller, result| {
                if result.is_ok() {
                    controller
                        .workspace
                        .toasts
                        .success("Reverted", &format!("A commit undoing {short} was added."));
                }
            },
        ),
        "reset-soft" => reset(controller, id, ResetMode::Soft, head),
        "reset-mixed" => reset(controller, id, ResetMode::Mixed, head),
        "reset-hard" => {
            let target = head_name(&head);
            let confirmation = Confirmation {
                title: format!("Hard reset {target}?"),
                message: format!(
                    "{target} moves to {short} and every uncommitted change in the working copy is discarded. This cannot be undone."
                ),
                confirm_text: "Reset hard".to_owned(),
                danger: true,
            };
            controller.confirm(confirmation, move |controller| {
                reset(controller, id, ResetMode::Hard, head);
            });
        }
        other => tracing::debug!(action = other, "unknown commit action"),
    }
}

fn full_ref(label: &RefLabel) -> String {
    let prefix = match label.kind {
        RefKind::Head => "",
        RefKind::LocalBranch => BRANCH_PREFIX,
        RefKind::RemoteBranch => REMOTE_PREFIX,
        RefKind::Tag => TAG_PREFIX,
    };
    format!("{prefix}{}", label.name)
}

fn reset(controller: &Rc<RepositoryController>, id: CommitId, mode: ResetMode, head: HeadState) {
    let target = head_name(&head).to_owned();
    let short = id.short().to_owned();
    let label = match mode {
        ResetMode::Soft => "Soft reset",
        ResetMode::Mixed => "Mixed reset",
        ResetMode::Hard => "Hard reset",
    };
    controller.run_git_action_then(
        label,
        move |context| {
            let repository = context.repository();
            repository.expect_head(&head)?;
            repository.reset(&id, mode)
        },
        move |controller, result| {
            if result.is_ok() {
                controller
                    .workspace
                    .toasts
                    .success("Reset", &format!("{target} now points at {short}."));
            }
        },
    );
}

fn push_tag(controller: &Rc<RepositoryController>, name: &str, target: &CommitId) {
    let remote = {
        let snapshot = controller.workspace.snapshot();
        let remotes = snapshot.remotes.as_deref().unwrap_or_default();
        default_remote(remotes, snapshot.upstream()).map(|index| remotes[index].name.clone())
    };
    match remote {
        Some(remote) => {
            controller.tag_command(Some((name, target)), TagAction::Push(&remote));
        }
        None => controller.workspace.toasts.error(
            "Push failed",
            "Cannot push: the repository has no remote.",
            "",
        ),
    }
}

fn is_double_click(previous: Option<&RefClick>, click: &RefClick) -> bool {
    previous.is_some_and(|previous| {
        previous.commit == click.commit
            && previous.name == click.name
            && click.at.saturating_duration_since(previous.at) <= DOUBLE_CLICK
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_resolve_to_their_own_full_ref() {
        let label = |kind| RefLabel {
            name: "x".to_owned(),
            kind,
            is_head: false,
        };
        assert_eq!(full_ref(&label(RefKind::LocalBranch)), "refs/heads/x");
        assert_eq!(full_ref(&label(RefKind::RemoteBranch)), "refs/remotes/x");
        assert_eq!(full_ref(&label(RefKind::Tag)), "refs/tags/x");
    }

    #[test]
    fn a_second_click_on_the_same_pill_soon_after_is_a_double_click() {
        let commit: CommitId = "1".repeat(40).parse().unwrap();
        let first = RefClick {
            commit: commit.clone(),
            name: "main".to_owned(),
            at: Instant::now(),
        };
        let soon = RefClick {
            at: first.at + Duration::from_millis(200),
            ..first.clone()
        };
        assert!(!is_double_click(None, &first));
        assert!(is_double_click(Some(&first), &soon));
        let late = RefClick {
            at: first.at + Duration::from_millis(900),
            ..first.clone()
        };
        assert!(!is_double_click(Some(&first), &late));
        let other = RefClick {
            name: "develop".to_owned(),
            ..soon.clone()
        };
        assert!(!is_double_click(Some(&first), &other));
    }
}
