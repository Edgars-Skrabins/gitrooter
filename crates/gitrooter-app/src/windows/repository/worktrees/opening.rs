use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use uuid::Uuid;

use crate::path_display::folder_name;
use crate::windows::repository::watching::canonical;
use crate::windows::repository::worktrees::WorktreesState;

const FNV_OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
const FNV_PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

impl WorktreesState {
    fn selected_path(&self) -> Option<PathBuf> {
        self.selected_entry().map(|entry| entry.worktree.path)
    }

    pub(super) fn open_selected(&self, open: fn(&Path) -> std::io::Result<()>, failure: &str) {
        let (Some(controller), Some(path)) = (self.controller.upgrade(), self.selected_path())
        else {
            return;
        };
        if let Err(error) = open(&path) {
            controller
                .workspace
                .toasts
                .error(failure, &error.to_string(), "");
        }
    }

    pub(super) fn open_window(&self) {
        let (Some(controller), Some(path)) = (self.controller.upgrade(), self.selected_path())
        else {
            return;
        };
        let Some(context) = controller.workspace.context() else {
            return;
        };
        let main = context
            .registry()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .find_by_path(&path)
            .cloned();
        let opened = match main {
            Some(main) if canonical(&main.path) != canonical(&path) => {
                let mut entry = main;
                entry.id = worktree_window_id(entry.id, &canonical(&path));
                entry.display_name = format!("{} · {}", entry.display_name, folder_name(&path));
                entry.path = path.clone();
                context.open_repository_entry(entry)
            }
            _ => context.open_repository(&path),
        };
        if let Err(error) = opened {
            controller.workspace.toasts.error(
                "Could not open the worktree",
                &error.to_string(),
                "",
            );
        }
    }
}

fn worktree_window_id(repository: Uuid, path: &Path) -> Uuid {
    let mut hash = FNV_OFFSET;
    for byte in path.to_string_lossy().to_lowercase().bytes() {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    Uuid::from_u128(repository.as_u128() ^ hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_windows_get_a_stable_id_of_their_own() {
        let repository = Uuid::from_u128(42);
        let first = worktree_window_id(repository, Path::new("/w/agent-01"));
        assert_eq!(
            first,
            worktree_window_id(repository, Path::new("/w/AGENT-01"))
        );
        assert_ne!(
            first,
            worktree_window_id(repository, Path::new("/w/agent-02"))
        );
        assert_ne!(first, repository);
        assert_ne!(
            first,
            worktree_window_id(Uuid::from_u128(43), Path::new("/w/agent-01"))
        );
    }
}
