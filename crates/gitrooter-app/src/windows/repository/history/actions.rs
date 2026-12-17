use std::rc::Rc;
use std::time::{Duration, Instant};

use gitrooter_git::{CommitId, GraphRow, Head, RefKind, RefLabel, Remote, ResetMode};
use slint::Model;

use crate::HistoryDialog;
use crate::windows::repository::history::rows::history_ref;
use crate::windows::repository::history::{HistoryView, index, state_of};
use crate::windows::repository::sync_target::push_target;
use crate::windows::repository::{Confirmation, RepositoryController};

const DEFAULT_REMOTE: &str = "origin";
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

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
        self.state.borrow_mut().menu_commit = commit;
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
        match action {
            "checkout" => controller.run_git_action_then(
                "Check out commit",
                move |context| context.repository().checkout_commit(&id),
                move |controller, result| {
                    if result.is_ok() {
                        controller
                            .toasts()
                            .success("Checked out", &format!("HEAD is now detached at {short}."));
                    }
                },
            ),
            "branch" => self.open_dialog(controller, HistoryDialog::CreateBranch, &row),
            "tag" => self.open_dialog(controller, HistoryDialog::CreateTag, &row),
            "cherry-pick" => controller.run_git_action_then(
                "Cherry-pick",
                move |context| context.repository().cherry_pick(&[id]),
                move |controller, result| {
                    if result.is_ok() {
                        controller.toasts().success(
                            "Cherry-picked",
                            &format!("{short} was applied to the current branch."),
                        );
                    }
                },
            ),
            "revert" => controller.run_git_action_then(
                "Revert",
                move |context| context.repository().revert(&id),
                move |controller, result| {
                    if result.is_ok() {
                        controller
                            .toasts()
                            .success("Reverted", &format!("A commit undoing {short} was added."));
                    }
                },
            ),
            "reset-soft" => reset(controller, id, ResetMode::Soft),
            "reset-mixed" => reset(controller, id, ResetMode::Mixed),
            "reset-hard" => {
                let target = current_name(controller);
                let confirmation = Confirmation {
                    title: format!("Hard reset {target}?"),
                    message: format!(
                        "{target} moves to {short} and every uncommitted change in the working copy is discarded. This cannot be undone."
                    ),
                    confirm_text: "Reset hard".to_owned(),
                    danger: true,
                };
                controller.confirm(confirmation, move |controller| {
                    reset(controller, id, ResetMode::Hard);
                });
            }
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
            "merge" => {
                let current = current_name(controller);
                controller.run_git_action_then(
                    "Merge",
                    {
                        let name = name.clone();
                        move |context| context.repository().merge(&name, false)
                    },
                    move |controller, result| {
                        if result.is_ok() {
                            controller
                                .toasts()
                                .success("Merged", &format!("{name} was merged into {current}."));
                        }
                    },
                );
            }
            "rebase" => {
                let current = current_name(controller);
                controller.run_git_action_then(
                    "Rebase",
                    {
                        let name = name.clone();
                        move |context| context.repository().rebase(&name)
                    },
                    move |controller, result| {
                        if result.is_ok() {
                            controller.toasts().success(
                                "Rebased",
                                &format!("{current} now sits on top of {name}."),
                            );
                        }
                    },
                );
            }
            "push" => push_ref(controller, &label),
            "delete" => delete_ref(controller, &label),
            other => tracing::debug!(action = other, "unknown ref action"),
        }
    }

    pub(super) fn dialog_accepted(
        &self,
        controller: &Rc<RepositoryController>,
        name: &str,
        checkout: bool,
        message: &str,
    ) {
        let Some((dialog, id)) = self.state.borrow().dialog.clone() else {
            return;
        };
        let ui = state_of(controller);
        if name.is_empty() || ui.get_dialog_busy() {
            return;
        }
        ui.set_dialog_busy(true);
        let name = name.to_owned();
        let created = name.clone();
        match dialog {
            HistoryDialog::CreateBranch => controller.run_git_action_then(
                "Create branch",
                move |context| {
                    context
                        .repository()
                        .create_branch(&name, Some(id.as_str()), checkout)
                },
                move |controller, result| {
                    let view = &controller.history;
                    state_of(controller).set_dialog_busy(false);
                    if result.is_ok() {
                        view.close_dialog(controller);
                        let message = if checkout {
                            format!("{created} is now checked out.")
                        } else {
                            format!("{created} was created.")
                        };
                        controller.toasts().success("Branch created", &message);
                    }
                },
            ),
            HistoryDialog::CreateTag => {
                let message = message.to_owned();
                controller.run_git_action_then(
                    "Create tag",
                    move |context| {
                        let message = (!message.is_empty()).then_some(message.as_str());
                        context.repository().create_tag(&name, &id, message)
                    },
                    move |controller, result| {
                        let view = &controller.history;
                        state_of(controller).set_dialog_busy(false);
                        if result.is_ok() {
                            view.close_dialog(controller);
                            controller
                                .toasts()
                                .success("Tag created", &format!("{created} was created."));
                        }
                    },
                );
            }
            HistoryDialog::None => ui.set_dialog_busy(false),
        }
    }

    pub(super) fn close_dialog(&self, controller: &Rc<RepositoryController>) {
        let ui = state_of(controller);
        if ui.get_dialog_busy() {
            return;
        }
        self.state.borrow_mut().dialog = None;
        ui.set_dialog(HistoryDialog::None);
    }

    fn open_dialog(
        &self,
        controller: &Rc<RepositoryController>,
        dialog: HistoryDialog,
        row: &GraphRow,
    ) {
        let ui = state_of(controller);
        self.state.borrow_mut().dialog = Some((dialog, row.commit.id.clone()));
        ui.set_dialog_busy(false);
        ui.set_dialog_target(format!("{} {}", row.commit.short_id, row.commit.subject).into());
        ui.set_dialog(dialog);
    }

    fn checkout_ref(
        &self,
        controller: &Rc<RepositoryController>,
        label: &RefLabel,
        row: &GraphRow,
    ) {
        let name = label.name.clone();
        match label.kind {
            RefKind::LocalBranch => switch_branch(controller, name),
            RefKind::RemoteBranch => {
                let (local, exists) = {
                    let snapshot = controller.snapshot();
                    let remotes = snapshot.remotes.as_deref().unwrap_or_default();
                    let local = split_remote(&name, remotes)
                        .map_or_else(|| name.clone(), |(_, branch)| branch.to_owned());
                    let exists = snapshot
                        .branches
                        .iter()
                        .flatten()
                        .any(|branch| branch.is_local && branch.name == local);
                    (local, exists)
                };
                if exists {
                    switch_branch(controller, local);
                } else {
                    let created = local.clone();
                    controller.run_git_action_then(
                        "Check out branch",
                        move |context| context.repository().checkout_remote_branch(&name, &local),
                        move |controller, result| {
                            if result.is_ok() {
                                controller.toasts().success(
                                    "Switched branch",
                                    &format!("{created} now tracks its remote branch."),
                                );
                            }
                        },
                    );
                }
            }
            RefKind::Tag => {
                let id: CommitId = row.commit.id.clone();
                controller.run_git_action_then(
                    "Check out tag",
                    move |context| context.repository().checkout_commit(&id),
                    move |controller, result| {
                        if result.is_ok() {
                            controller.toasts().success(
                                "Checked out",
                                &format!("HEAD is now detached at {name}."),
                            );
                        }
                    },
                );
            }
            RefKind::Head => {}
        }
    }
}

fn switch_branch(controller: &Rc<RepositoryController>, name: String) {
    let switched = name.clone();
    controller.run_git_action_then(
        "Check out branch",
        move |context| context.repository().checkout_branch(&name),
        move |controller, result| {
            if result.is_ok() {
                controller.toasts().success(
                    "Switched branch",
                    &format!("{switched} is now checked out."),
                );
            }
        },
    );
}

fn reset(controller: &Rc<RepositoryController>, id: CommitId, mode: ResetMode) {
    let target = current_name(controller);
    let short = id.short().to_owned();
    let label = match mode {
        ResetMode::Soft => "Soft reset",
        ResetMode::Mixed => "Mixed reset",
        ResetMode::Hard => "Hard reset",
    };
    controller.run_git_action_then(
        label,
        move |context| context.repository().reset(&id, mode),
        move |controller, result| {
            if result.is_ok() {
                controller
                    .toasts()
                    .success("Reset", &format!("{target} now points at {short}."));
            }
        },
    );
}

fn push_ref(controller: &Rc<RepositoryController>, label: &RefLabel) {
    let name = label.name.clone();
    match label.kind {
        RefKind::LocalBranch => {
            let target = {
                let snapshot = controller.snapshot();
                push_target(
                    Some(&Head::Branch(name.clone())),
                    snapshot.branches.as_deref().unwrap_or_default(),
                    snapshot.remotes.as_deref().unwrap_or_default(),
                )
            };
            let target = match target {
                Ok(target) => target,
                Err(error) => {
                    controller
                        .toasts()
                        .error("Push failed", &format!("Cannot push: {error}."), "");
                    return;
                }
            };
            let message = format!("Pushed {} to {}.", target.branch, target.remote);
            controller.run_git_action_then(
                "Push",
                move |context| {
                    context.repository().push(
                        &target.remote,
                        &target.branch,
                        target.set_upstream,
                        false,
                        context.credential(),
                        context.reporter(),
                    )
                },
                move |controller, result| {
                    if result.is_ok() {
                        controller.toasts().success("Pushed", &message);
                    }
                },
            );
        }
        RefKind::Tag => {
            let remote =
                default_remote(controller.snapshot().remotes.as_deref().unwrap_or_default());
            let Some(remote) = remote else {
                controller.toasts().error(
                    "Push failed",
                    "Cannot push: the repository has no remote.",
                    "",
                );
                return;
            };
            let message = format!("Pushed tag {name} to {remote}.");
            controller.run_git_action_then(
                "Push tag",
                move |context| {
                    context
                        .repository()
                        .push_tag(&remote, &name, context.credential())
                },
                move |controller, result| {
                    if result.is_ok() {
                        controller.toasts().success("Pushed", &message);
                    }
                },
            );
        }
        RefKind::RemoteBranch | RefKind::Head => {}
    }
}

fn delete_ref(controller: &Rc<RepositoryController>, label: &RefLabel) {
    let name = label.name.clone();
    let (title, message, remote) = match label.kind {
        RefKind::LocalBranch => (
            format!("Delete branch {name}?"),
            format!(
                "The local branch {name} is deleted. Git refuses if it has commits that are not merged anywhere else."
            ),
            None,
        ),
        RefKind::RemoteBranch => {
            let split = split_remote(
                &name,
                controller.snapshot().remotes.as_deref().unwrap_or_default(),
            )
            .map(|(remote, branch)| (remote.to_owned(), branch.to_owned()));
            let Some((remote, branch)) = split else {
                return;
            };
            (
                format!("Delete {name} on {remote}?"),
                format!("The branch {branch} is deleted on the remote {remote} for everyone."),
                Some((remote, branch)),
            )
        }
        RefKind::Tag => (
            format!("Delete tag {name}?"),
            format!("The local tag {name} is deleted. Copies on remotes are kept."),
            None,
        ),
        RefKind::Head => return,
    };
    let kind = label.kind;
    let confirmation = Confirmation {
        title,
        message,
        confirm_text: "Delete".to_owned(),
        danger: true,
    };
    controller.confirm(confirmation, move |controller| {
        let deleted = name.clone();
        controller.run_git_action_then(
            "Delete",
            move |context| match (kind, remote) {
                (RefKind::RemoteBranch, Some((remote, branch))) => context
                    .repository()
                    .delete_remote_branch(&remote, &branch, context.credential()),
                (RefKind::Tag, _) => context.repository().delete_tag(&name),
                _ => context.repository().delete_branch(&name, false),
            },
            move |controller, result| {
                if result.is_ok() {
                    controller
                        .toasts()
                        .success("Deleted", &format!("{deleted} was deleted."));
                }
            },
        );
    });
}

fn is_double_click(previous: Option<&RefClick>, click: &RefClick) -> bool {
    previous.is_some_and(|previous| {
        previous.commit == click.commit
            && previous.name == click.name
            && click.at.saturating_duration_since(previous.at) <= DOUBLE_CLICK
    })
}

fn current_name(controller: &RepositoryController) -> String {
    match controller.snapshot().info.as_ref().map(|info| &info.head) {
        Some(Head::Branch(name)) => name.clone(),
        _ => "HEAD".to_owned(),
    }
}

fn default_remote(remotes: &[Remote]) -> Option<String> {
    remotes
        .iter()
        .find(|remote| remote.name == DEFAULT_REMOTE)
        .or_else(|| remotes.first())
        .map(|remote| remote.name.clone())
}

fn split_remote<'a>(name: &'a str, remotes: &[Remote]) -> Option<(&'a str, &'a str)> {
    remotes
        .iter()
        .filter_map(|remote| {
            let rest = name.strip_prefix(remote.name.as_str())?.strip_prefix('/')?;
            Some((&name[..remote.name.len()], rest))
        })
        .max_by_key(|(remote, _)| remote.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(name: &str) -> Remote {
        Remote {
            name: name.to_owned(),
            fetch_url: None,
            push_url: None,
        }
    }

    #[test]
    fn remote_branch_names_split_on_the_longest_remote() {
        let remotes = [remote("origin"), remote("team"), remote("team/backup")];
        assert_eq!(
            split_remote("origin/feature/x", &remotes),
            Some(("origin", "feature/x"))
        );
        assert_eq!(
            split_remote("team/backup/main", &remotes),
            Some(("team/backup", "main"))
        );
        assert_eq!(split_remote("team/main", &remotes), Some(("team", "main")));
        assert_eq!(split_remote("other/main", &remotes), None);
        assert_eq!(split_remote("originx/main", &remotes), None);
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

    #[test]
    fn tags_push_to_origin_first() {
        assert_eq!(
            default_remote(&[remote("upstream"), remote("origin")]),
            Some("origin".to_owned())
        );
        assert_eq!(
            default_remote(&[remote("upstream")]),
            Some("upstream".to_owned())
        );
        assert_eq!(default_remote(&[]), None);
    }
}
