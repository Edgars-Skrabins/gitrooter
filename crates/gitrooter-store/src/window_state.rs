use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::document::{load_document, save_document};
use crate::{Loaded, Result, StorePaths};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPosition {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryTab {
    #[default]
    History,
    Changes,
    Worktrees,
    PullRequests,
    Branches,
    Stashes,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeDiffMode {
    #[default]
    Uncommitted,
    AgainstBranch,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommitMessage {
    pub summary: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmendDraft {
    pub head: String,
    pub original: CommitMessage,
    pub edited: CommitMessage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictChoice {
    Ours,
    Theirs,
    Both,
    Edited(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictDraft {
    pub sides: String,
    pub choice: Option<ConflictChoice>,
    pub editing: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    pub position: Option<WindowPosition>,
    pub size: Option<WindowSize>,
    pub maximized: bool,
    pub selected_tab: RepositoryTab,
    pub sidebar_width: Option<f32>,
    pub splitter_positions: BTreeMap<String, f32>,
    pub view_choices: BTreeMap<String, bool>,
    pub worktree_diff_mode: WorktreeDiffMode,
    pub worktree_base_branch: Option<String>,
    pub commit_message: CommitMessage,
    pub amend: Option<AmendDraft>,
    pub conflicts: BTreeMap<String, Vec<ConflictDraft>>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl WindowState {
    pub fn view_choice(&self, key: &str) -> Option<bool> {
        self.view_choices.get(key).copied()
    }

    pub fn set_view_choice(&mut self, key: &str, chosen: bool) {
        self.view_choices.insert(key.to_owned(), chosen);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowStates {
    windows: BTreeMap<Uuid, WindowState>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl WindowStates {
    pub fn load(paths: &StorePaths) -> Result<Loaded<Self>> {
        load_document(&paths.window_state_file())
    }

    pub fn save(&self, paths: &StorePaths) -> Result<()> {
        save_document(&paths.window_state_file(), self)
    }

    pub fn get(&self, repository: Uuid) -> Option<&WindowState> {
        self.windows.get(&repository)
    }

    pub fn set(&mut self, repository: Uuid, state: WindowState) {
        self.windows.insert(repository, state);
    }

    pub fn remove(&mut self, repository: Uuid) -> Option<WindowState> {
        self.windows.remove(&repository)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn temp_paths(dir: &TempDir) -> StorePaths {
        StorePaths::new(dir.path().join("config"), dir.path().join("data"))
    }

    fn sample_state() -> WindowState {
        WindowState {
            position: Some(WindowPosition { x: -40, y: 120 }),
            size: Some(WindowSize {
                width: 1280,
                height: 800,
            }),
            maximized: true,
            selected_tab: RepositoryTab::Worktrees,
            sidebar_width: Some(260.5),
            splitter_positions: BTreeMap::from([
                ("worktrees".to_string(), 0.35),
                ("changes".to_string(), 0.5),
            ]),
            worktree_diff_mode: WorktreeDiffMode::AgainstBranch,
            worktree_base_branch: Some("origin/develop".to_string()),
            ..WindowState::default()
        }
    }

    #[test]
    fn window_states_round_trip_per_repository() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let mut states = WindowStates::default();
        states.set(first, sample_state());
        states.set(second, WindowState::default());
        states.save(&paths).unwrap();
        assert!(paths.window_state_file().is_file());
        let reloaded = WindowStates::load(&paths).unwrap().value;
        assert_eq!(reloaded, states);
        assert_eq!(reloaded.get(first), Some(&sample_state()));
        assert_eq!(reloaded.get(second), Some(&WindowState::default()));
        assert_eq!(reloaded.get(Uuid::new_v4()), None);
    }

    #[test]
    fn remove_forgets_repository() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        let id = Uuid::new_v4();
        let mut states = WindowStates::default();
        states.set(id, sample_state());
        assert_eq!(states.remove(id), Some(sample_state()));
        states.save(&paths).unwrap();
        assert_eq!(WindowStates::load(&paths).unwrap().value.get(id), None);
    }

    #[test]
    fn unknown_fields_are_kept() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        let id = Uuid::new_v4();
        let content = serde_json::json!({
            "version": 1,
            "launcher": {"width": 960},
            "windows": {
                id.to_string(): {"maximized": true, "zoom": 1.25}
            }
        });
        fs::create_dir_all(paths.data_dir()).unwrap();
        fs::write(paths.window_state_file(), content.to_string()).unwrap();
        let mut states = WindowStates::load(&paths).unwrap().value;
        let mut state = states.get(id).unwrap().clone();
        assert!(state.maximized);
        state.selected_tab = RepositoryTab::Changes;
        states.set(id, state);
        states.save(&paths).unwrap();
        let raw: Value =
            serde_json::from_slice(&fs::read(paths.window_state_file()).unwrap()).unwrap();
        let window = &raw["windows"][id.to_string()];
        assert_eq!(raw["launcher"]["width"], 960);
        assert_eq!(window["zoom"], 1.25);
        assert_eq!(window["selected_tab"], "changes");
    }

    #[test]
    fn unreadable_window_leaves_the_others() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        let (kept, broken) = (Uuid::new_v4(), Uuid::new_v4());
        let mut states = WindowStates::default();
        states.set(kept, sample_state());
        states.set(broken, sample_state());
        states.save(&paths).unwrap();
        let file = paths.window_state_file();
        let mut raw: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        raw["windows"][broken.to_string()]["selected_tab"] = "future".into();
        fs::write(&file, raw.to_string()).unwrap();
        let loaded = WindowStates::load(&paths).unwrap();
        assert_eq!(loaded.value.get(kept), Some(&sample_state()));
        assert_eq!(loaded.value.get(broken), None);
        assert_eq!(
            loaded.recovered.unwrap().unreadable,
            Some(vec!["windows".to_string()])
        );
    }

    #[test]
    fn corrupt_file_recovers_to_no_windows() {
        let dir = TempDir::new().unwrap();
        let paths = temp_paths(&dir);
        fs::create_dir_all(paths.data_dir()).unwrap();
        fs::write(paths.window_state_file(), b"\0\0\0").unwrap();
        let loaded = WindowStates::load(&paths).unwrap();
        assert_eq!(loaded.value, WindowStates::default());
        assert!(loaded.recovered.unwrap().backup.is_file());
    }
}
