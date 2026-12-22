use std::path::PathBuf;
use std::sync::Arc;

use gitrooter_git::{Head, Worktree};
use rfd::AsyncFileDialog;

use crate::path_display::folder_name;
use crate::windows::repository::Confirmation;
use crate::windows::repository::handlers::{confirmed, finished};
use crate::windows::repository::worktrees::WorktreesView;
use crate::windows::repository::worktrees::rows::{WorktreeEntry, can_prune};

impl WorktreesView {
    fn entry_by_id(&self, id: &str) -> Option<WorktreeEntry> {
        self.entries
            .borrow()
            .iter()
            .find(|entry| entry.worktree.path.display().to_string() == id)
            .cloned()
    }

    pub(super) fn locate(&self, id: &str) {
        let Some(entry) = self.entry_by_id(id) else {
            return;
        };
        let mut dialog = AsyncFileDialog::new().set_title(format!("Locate {}", entry.name()));
        if let Some(parent) = entry.worktree.path.parent().filter(|dir| dir.is_dir()) {
            dialog = dialog.set_directory(parent);
        }
        let weak = self.this.clone();
        let picked = slint::spawn_local(async move {
            let Some(folder) = dialog.pick_folder().await else {
                return;
            };
            let (Some(view), path) = (weak.upgrade(), folder.path().to_path_buf()) else {
                return;
            };
            view.relocate(entry.worktree.path, path);
        });
        if let Err(error) = picked {
            tracing::error!(%error, "could not show the folder picker");
        }
    }

    fn relocate(&self, missing: PathBuf, path: PathBuf) {
        let name = folder_name(&path);
        self.workspace.run_git_action_then(
            "Locate worktree",
            move |action| action.repository().relocate_worktree(&missing, &path),
            finished(&self.this, move |view, result| {
                if result.is_ok() {
                    view.workspace
                        .toasts
                        .success("Worktree repaired", &format!("{name} is linked again."));
                }
            }),
        );
    }

    pub(super) fn prune_one(&self, id: &str) {
        let Some(entry) = self.entry_by_id(id) else {
            return;
        };
        if !can_prune(&entry.worktree) {
            return;
        }
        let name = entry.name();
        let path = entry.worktree.path.clone();
        self.workspace.confirm(
            Confirmation {
                title: format!("Prune {name}?"),
                message: prune_message(std::slice::from_ref(&entry.worktree)),
                confirm_text: "Prune".to_owned(),
                danger: true,
            },
            confirmed(&self.this, move |view| view.prune(vec![path])),
        );
    }

    pub(super) fn prune_stale(&self) {
        let repository = Arc::clone(&self.workspace.repository);
        self.ui(|ui| ui.set_pruning(true));
        let weak = self.this.clone();
        self.workspace.spawn(
            move || repository.prune_worktrees(true),
            move |result| {
                if let Some(view) = weak.upgrade() {
                    view.ui(|ui| ui.set_pruning(false));
                    view.confirm_prune(result);
                }
            },
        );
    }

    fn confirm_prune(&self, result: gitrooter_git::Result<Vec<Worktree>>) {
        let stale: Vec<Worktree> = match result {
            Ok(worktrees) => worktrees.into_iter().filter(can_prune).collect(),
            Err(error) => {
                self.workspace.toasts.error(
                    "Could not check for stale worktrees",
                    &error.to_string(),
                    "",
                );
                return;
            }
        };
        if stale.is_empty() {
            self.workspace.toasts.info(
                "Nothing to prune",
                "Every registered worktree folder exists.",
            );
            return;
        }
        let paths: Vec<PathBuf> = stale.iter().map(|worktree| worktree.path.clone()).collect();
        self.workspace.confirm(
            Confirmation {
                title: prune_title(stale.len()),
                message: prune_message(&stale),
                confirm_text: "Prune".to_owned(),
                danger: true,
            },
            confirmed(&self.this, move |view| view.prune(paths)),
        );
    }

    fn prune(&self, paths: Vec<PathBuf>) {
        self.ui(|ui| ui.set_pruning(true));
        self.workspace.run_git_action_then(
            "Prune worktrees",
            move |action| action.repository().prune_worktrees_matching(&paths),
            finished(
                &self.this,
                move |view, result: gitrooter_git::Result<Vec<Worktree>>| {
                    view.ui(|ui| ui.set_pruning(false));
                    match result {
                        Ok(pruned) if pruned.is_empty() => view.workspace.toasts.info(
                            "Nothing was pruned",
                            "The worktrees were found again or are locked.",
                        ),
                        Ok(pruned) => view.workspace.toasts.success(&prune_done(pruned.len()), ""),
                        Err(_) => {}
                    }
                },
            ),
        );
    }
}

fn prune_title(count: usize) -> String {
    match count {
        1 => "Prune 1 stale worktree?".to_owned(),
        count => format!("Prune {count} stale worktrees?"),
    }
}

fn prune_message(stale: &[Worktree]) -> String {
    let is_one = stale.len() == 1;
    let (on_branches, detached): (Vec<&Worktree>, Vec<&Worktree>) = stale
        .iter()
        .partition(|worktree| matches!(worktree.head, Some(Head::Branch(_) | Head::Unborn(_))));
    let intro = if is_one {
        "Git's record of this missing worktree will be removed. Changes that were staged there but not committed are lost."
    } else {
        "Git's records of these missing worktrees will be removed. Changes that were staged there but not committed are lost."
    };
    let mut parts = vec![intro.to_owned()];
    if !detached.is_empty() {
        parts.push(format!(
            "Warning: not on a branch, so commits made there can be lost for good. Create a branch at the commit first if you still need it:\n{}",
            prune_list(&detached)
        ));
    }
    if !on_branches.is_empty() {
        let kept = if is_one {
            "Its branch is kept:"
        } else {
            "Branches are kept:"
        };
        parts.push(format!("{kept}\n{}", prune_list(&on_branches)));
    }
    parts.join("\n\n")
}

fn prune_list(worktrees: &[&Worktree]) -> String {
    worktrees
        .iter()
        .map(|worktree| {
            let path = worktree.path.display();
            match &worktree.head {
                Some(Head::Detached(commit)) => format!("• {path} at commit {}", commit.short()),
                _ => format!("• {path}"),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn prune_done(count: usize) -> String {
    match count {
        1 => "Pruned 1 worktree".to_owned(),
        count => format!("Pruned {count} worktrees"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gitrooter_git::WorktreeState;

    use super::*;

    fn worktree(path: &str) -> Worktree {
        Worktree {
            path: PathBuf::from(path),
            is_main: false,
            is_current: false,
            head: Some(Head::Branch("main".to_owned())),
            problem: None,
            head_commit: None,
            is_bare: false,
            is_locked: false,
            lock_reason: None,
            is_prunable: true,
            prunable_reason: None,
            state: WorktreeState::Missing,
            last_modified: None,
        }
    }

    #[test]
    fn prune_texts_list_every_worktree() {
        let stale = [worktree("/w/old-spike"), worktree("/w/gone")];
        assert_eq!(prune_title(1), "Prune 1 stale worktree?");
        assert_eq!(prune_title(2), "Prune 2 stale worktrees?");
        let message = prune_message(&stale);
        assert!(message.contains(&format!("• {}", Path::new("/w/old-spike").display())));
        assert!(message.contains(&format!("• {}", Path::new("/w/gone").display())));
        assert!(message.starts_with("Git's records of these"));
        assert!(prune_message(&stale[..1]).starts_with("Git's record of this"));
        assert!(!message.contains("Warning"));
        let detached = Worktree {
            head: Some(Head::Detached("3f2a91c".repeat(6)[..40].parse().unwrap())),
            ..worktree("/w/loose")
        };
        let message = prune_message(&[worktree("/w/gone"), detached.clone()]);
        let (lost, kept) = message.split_once("Branches are kept").unwrap();
        assert!(lost.contains("Warning: not on a branch"));
        assert!(kept.contains("gone") && !kept.contains("loose"));
        assert!(lost.contains("loose at commit 3f2a91c") && !lost.contains("gone"));
        assert!(!prune_message(&[detached]).contains("branch is kept"));
        assert_eq!(prune_done(3), "Pruned 3 worktrees");
        assert_eq!(prune_done(1), "Pruned 1 worktree");
    }
}
