mod bindings;
mod commit;
mod commit_message;
mod conflict_draft;
mod conflict_rows;
mod conflicts;
mod diff;
mod diff_load;
mod external_tool;
mod file_action;
mod file_list;
mod file_menu;
mod ignore;
mod patch_action;
mod rows;
mod staging;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use gitrooter_git::{CommitId, Diff};
use gitrooter_store::{AmendDraft, CommitMessage};
use slint::{ComponentHandle, SharedString, VecModel};

use crate::model_index::count;
use crate::requests::Requests;
use crate::windows::WindowController;
use crate::windows::repository::changes::conflicts::ConflictEditor;
use crate::windows::repository::changes::diff_load::DiffLoad;
use crate::windows::repository::changes::file_action::FileAction;
use crate::windows::repository::changes::file_list::{
    ChangeArea, ChangeLists, FileChange, ListEntry, flat_entries, neighbour, replacement,
    tree_entries,
};
use crate::windows::repository::changes::patch_action::PatchOperation;
use crate::windows::repository::changes::rows::{view_area, view_row};
use crate::windows::repository::diff_panes::{DiffEvent, DiffPane};
use crate::windows::repository::model_sync::sync_model;
use crate::windows::repository::{ReloadKind, RepositoryController, RepositoryView};
use crate::{ChangesRow, ChangesViewState};

const UNSTAGED_TREE: &str = "changes-unstaged-tree";
const STAGED_TREE: &str = "changes-staged-tree";
const AREAS: [ChangeArea; 3] = [
    ChangeArea::Conflicted,
    ChangeArea::Unstaged,
    ChangeArea::Staged,
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Selected {
    area: ChangeArea,
    path: String,
}

struct Shown {
    selected: Selected,
    load: DiffLoad,
    diff: Arc<Diff>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MenuTarget {
    area: ChangeArea,
    key: String,
    folder: bool,
}

struct Amending {
    head: CommitId,
    loaded: Option<CommitMessage>,
}

#[derive(Default)]
struct State {
    lists: ChangeLists,
    loaded: bool,
    selected: Option<Selected>,
    trees: HashSet<ChangeArea>,
    collapsed: HashMap<ChangeArea, HashSet<String>>,
    shown: Option<Shown>,
    menu_target: Option<MenuTarget>,
    draft: Option<CommitMessage>,
    unfinished_amend: Option<AmendDraft>,
    amending: Option<Amending>,
    committing: bool,
}

pub struct ChangesView {
    controller: Weak<RepositoryController>,
    diff: Rc<DiffPane>,
    conflicted_rows: Rc<VecModel<ChangesRow>>,
    unstaged_rows: Rc<VecModel<ChangesRow>>,
    staged_rows: Rc<VecModel<ChangesRow>>,
    state: RefCell<State>,
    diff_requests: Requests,
    conflicts: ConflictEditor,
}

impl ChangesView {
    pub fn new(controller: Weak<RepositoryController>, diff: Rc<DiffPane>) -> ChangesView {
        ChangesView {
            controller,
            diff,
            conflicted_rows: Rc::new(VecModel::default()),
            unstaged_rows: Rc::new(VecModel::default()),
            staged_rows: Rc::new(VecModel::default()),
            state: RefCell::new(State::default()),
            diff_requests: Requests::default(),
            conflicts: ConflictEditor::default(),
        }
    }

    fn rows(&self, area: ChangeArea) -> &Rc<VecModel<ChangesRow>> {
        match area {
            ChangeArea::Conflicted => &self.conflicted_rows,
            ChangeArea::Unstaged => &self.unstaged_rows,
            ChangeArea::Staged => &self.staged_rows,
        }
    }

    fn selected(&self) -> Option<Selected> {
        self.state.borrow().selected.clone()
    }

    fn selected_file(&self) -> Option<(ChangeArea, FileChange)> {
        let state = self.state.borrow();
        let selected = state.selected.as_ref()?;
        let file = state.lists.find(selected.area, &selected.path)?.clone();
        Some((selected.area, file))
    }

    fn status_changed(&self, controller: &Rc<RepositoryController>) {
        let Some(lists) = controller
            .snapshot()
            .status
            .as_ref()
            .map(ChangeLists::from_status)
        else {
            return;
        };
        let keep = {
            let mut state = self.state.borrow_mut();
            let previous = std::mem::replace(&mut state.lists, lists);
            state.loaded = true;
            let selected = state
                .selected
                .clone()
                .and_then(|selected| next_selection(&previous, &state.lists, &selected))
                .or_else(|| first_file(&state.lists));
            let keep = selected.is_some() && selected == state.selected;
            state.selected = selected;
            keep
        };
        self.conflicts.keep_only(controller, |path| {
            let state = self.state.borrow();
            state.lists.find(ChangeArea::Conflicted, path).is_some()
        });
        self.refresh_lists(controller);
        self.refresh_selection(controller);
        self.resume_amend(controller);
        self.stop_outdated_amend(controller);
        self.refresh_commit(controller);
        self.load_diff(controller, keep);
    }

    fn entries(&self, area: ChangeArea) -> Vec<ListEntry> {
        let state = self.state.borrow();
        let files = state.lists.list(area);
        if area != ChangeArea::Conflicted && state.trees.contains(&area) {
            let collapsed = state.collapsed.get(&area).cloned().unwrap_or_default();
            tree_entries(files, &collapsed)
        } else {
            flat_entries(files)
        }
    }

    fn refresh_lists(&self, controller: &Rc<RepositoryController>) {
        for area in AREAS {
            let rows = self.entries(area).iter().map(view_row).collect();
            sync_model(self.rows(area), rows);
        }
        let state = self.state.borrow();
        let ui = global(controller);
        ui.set_loaded(state.loaded);
        ui.set_unstaged_count(count(state.lists.unstaged.len()));
        ui.set_staged_count(count(state.lists.staged.len()));
    }

    fn refresh_selection(&self, controller: &Rc<RepositoryController>) {
        let ui = global(controller);
        match self.selected() {
            Some(selected) => {
                ui.set_selected_area(view_area(selected.area));
                ui.set_selected_key(selected.path.into());
            }
            None => ui.set_selected_key(SharedString::new()),
        }
    }

    fn select(&self, controller: &Rc<RepositoryController>, area: ChangeArea, path: String) {
        let selected = Selected { area, path };
        if self.state.borrow().selected.as_ref() == Some(&selected) {
            return;
        }
        self.state.borrow_mut().selected = Some(selected);
        self.refresh_selection(controller);
        self.load_diff(controller, false);
    }

    fn row_clicked(
        &self,
        controller: &Rc<RepositoryController>,
        area: ChangeArea,
        row: &ChangesRow,
    ) {
        if row.folder {
            {
                let mut state = self.state.borrow_mut();
                let collapsed = state.collapsed.entry(area).or_default();
                if !collapsed.remove(row.key.as_str()) {
                    collapsed.insert(row.key.to_string());
                }
            }
            self.refresh_lists(controller);
        } else {
            self.select(controller, area, row.key.to_string());
        }
    }

    fn tree_toggled(&self, controller: &Rc<RepositoryController>, area: ChangeArea, tree: bool) {
        {
            let mut state = self.state.borrow_mut();
            if tree {
                state.trees.insert(area);
            } else {
                state.trees.remove(&area);
            }
        }
        if let Some(key) = tree_choice(area) {
            controller.save_view_choice(key, tree);
        }
        self.refresh_lists(controller);
    }

    fn move_selection(&self, controller: &Rc<RepositoryController>, delta: isize) {
        let Some(selected) = self.selected() else {
            if let Some(first) = first_file(&self.state.borrow().lists) {
                self.select(controller, first.area, first.path);
            }
            return;
        };
        if let Some(path) = neighbour(&self.entries(selected.area), &selected.path, delta) {
            self.select(controller, selected.area, path);
            return;
        }
        let position = AREAS
            .iter()
            .position(|area| *area == selected.area)
            .unwrap_or_default();
        let others: Vec<ChangeArea> = if delta > 0 {
            AREAS[position + 1..].to_vec()
        } else {
            AREAS[..position].iter().rev().copied().collect()
        };
        for area in others {
            let entries = self.entries(area);
            if let Some(path) = neighbour(&entries, "", delta) {
                self.select(controller, area, path);
                return;
            }
        }
    }
}

impl RepositoryView for ChangesView {
    fn start(&self) {
        if let Some(controller) = self.controller.upgrade() {
            self.setup(&controller);
        }
    }

    fn on_reloaded(&self, kind: ReloadKind) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        match kind {
            ReloadKind::Status => self.status_changed(&controller),
            ReloadKind::Remotes | ReloadKind::Info => self.refresh_commit(&controller),
            _ => {}
        }
    }

    fn on_diff(&self, event: DiffEvent) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        match event {
            DiffEvent::SelectionChanged => self.refresh_patch_actions(&controller),
            DiffEvent::OptionsChanged => self.load_diff(&controller, true),
            DiffEvent::OpenFile(_) => {
                self.file_action(&controller, FileAction::Open);
            }
            DiffEvent::ShowHistory(_) => {
                self.file_action(&controller, FileAction::History);
            }
            DiffEvent::HunkAction { id, hunk } => {
                if let Some(operation) = PatchOperation::from_id(&id) {
                    self.hunk_action(&controller, operation, hunk);
                }
            }
        }
    }
}

fn next_selection(
    previous: &ChangeLists,
    current: &ChangeLists,
    selected: &Selected,
) -> Option<Selected> {
    if let Some(path) = replacement(
        previous.list(selected.area),
        current.list(selected.area),
        &selected.path,
    ) {
        return Some(Selected {
            area: selected.area,
            path,
        });
    }
    AREAS
        .into_iter()
        .find(|area| current.find(*area, &selected.path).is_some())
        .map(|area| Selected {
            area,
            path: selected.path.clone(),
        })
}

fn first_file(lists: &ChangeLists) -> Option<Selected> {
    AREAS.into_iter().find_map(|area| {
        lists.list(area).first().map(|file| Selected {
            area,
            path: file.path.clone(),
        })
    })
}

fn tree_choice(area: ChangeArea) -> Option<&'static str> {
    match area {
        ChangeArea::Unstaged => Some(UNSTAGED_TREE),
        ChangeArea::Staged => Some(STAGED_TREE),
        ChangeArea::Conflicted => None,
    }
}

fn global(controller: &RepositoryController) -> ChangesViewState<'_> {
    controller.component().global::<ChangesViewState>()
}

#[cfg(test)]
mod tests {

    use crate::windows::repository::changes::file_list::ChangeStatus;

    use super::*;

    fn lists(unstaged: &[&str], staged: &[&str]) -> ChangeLists {
        let files = |paths: &[&str]| {
            paths
                .iter()
                .map(|path| FileChange {
                    path: (*path).to_owned(),
                    original_path: None,
                    status: ChangeStatus::Modified,
                })
                .collect()
        };
        ChangeLists {
            conflicted: Vec::new(),
            unstaged: files(unstaged),
            staged: files(staged),
        }
    }

    fn selected(area: ChangeArea, path: &str) -> Selected {
        Selected {
            area,
            path: path.to_owned(),
        }
    }

    #[test]
    fn selection_follows_live_updates() {
        let before = lists(&["a", "b", "c"], &[]);
        let same = lists(&["a", "b", "c"], &[]);
        assert_eq!(
            next_selection(&before, &same, &selected(ChangeArea::Unstaged, "b")),
            Some(selected(ChangeArea::Unstaged, "b"))
        );
        let staged_b = lists(&["a", "c"], &["b"]);
        assert_eq!(
            next_selection(&before, &staged_b, &selected(ChangeArea::Unstaged, "b")),
            Some(selected(ChangeArea::Unstaged, "c"))
        );
        let all_staged = lists(&[], &["a", "b", "c"]);
        assert_eq!(
            next_selection(&before, &all_staged, &selected(ChangeArea::Unstaged, "b")),
            Some(selected(ChangeArea::Staged, "b"))
        );
        assert_eq!(
            next_selection(
                &before,
                &lists(&[], &[]),
                &selected(ChangeArea::Unstaged, "b")
            ),
            None
        );
    }

    #[test]
    fn picks_the_first_file_conflicts_first() {
        assert_eq!(first_file(&lists(&[], &[])), None);
        assert_eq!(
            first_file(&lists(&[], &["s"])),
            Some(selected(ChangeArea::Staged, "s"))
        );
        let mut with_conflict = lists(&["u"], &[]);
        with_conflict.conflicted.push(FileChange {
            path: "c".to_owned(),
            original_path: None,
            status: ChangeStatus::Conflicted,
        });
        assert_eq!(
            first_file(&with_conflict),
            Some(selected(ChangeArea::Conflicted, "c"))
        );
    }
}
