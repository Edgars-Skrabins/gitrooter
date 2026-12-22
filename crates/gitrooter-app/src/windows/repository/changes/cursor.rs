use slint::SharedString;

use crate::model_index::count;
use crate::windows::repository::changes::file_action::{FileAction, toggle_action};
use crate::windows::repository::changes::file_list::{
    ChangeArea, ListEntry, neighbour, parent_folder,
};
use crate::windows::repository::changes::rows::view_area;
use crate::windows::repository::changes::{AREAS, ChangesView, Selected, first_file, global};

impl ChangesView {
    fn cursor(&self) -> Option<Selected> {
        let state = self.state.borrow();
        state.folder.clone().or_else(|| state.selected.clone())
    }

    pub(super) fn refresh_selection(&self) {
        let folder = self.visible_folder();
        self.state.borrow_mut().folder = folder;
        let ui = global(&self.workspace);
        let Some(cursor) = self.cursor() else {
            ui.set_selected_key(SharedString::new());
            ui.set_selected_index(-1);
            return;
        };
        let index = self
            .entries(cursor.area)
            .iter()
            .position(|entry| entry.key == cursor.path);
        ui.set_selected_area(view_area(cursor.area));
        ui.set_selected_key(cursor.path.into());
        ui.set_selected_index(index.map_or(-1, count));
    }

    fn visible_folder(&self) -> Option<Selected> {
        let (folder, selected) = {
            let state = self.state.borrow();
            (state.folder.clone(), state.selected.clone())
        };
        if let Some(folder) = folder
            && contains(&self.entries(folder.area), &folder.path)
        {
            return Some(folder);
        }
        let selected = selected?;
        let entries = self.entries(selected.area);
        if contains(&entries, &selected.path) {
            return None;
        }
        parent_folder(&entries, &selected.path).map(|entry| Selected {
            area: selected.area,
            path: entry.key.clone(),
        })
    }

    fn move_to(&self, area: ChangeArea, entry: &ListEntry) {
        if entry.folder {
            self.state.borrow_mut().folder = Some(Selected {
                area,
                path: entry.key.clone(),
            });
            self.refresh_selection();
        } else {
            self.select(area, entry.key.clone());
        }
    }

    pub(super) fn move_selection(&self, delta: isize) {
        let Some(cursor) = self.cursor() else {
            let first = first_file(&self.state.borrow().lists);
            if let Some(first) = first {
                self.select(first.area, first.path);
            }
            return;
        };
        if let Some(entry) = neighbour(&self.entries(cursor.area), &cursor.path, delta) {
            self.move_to(cursor.area, entry);
            return;
        }
        let position = AREAS
            .iter()
            .position(|area| *area == cursor.area)
            .unwrap_or_default();
        let others: Vec<ChangeArea> = if delta > 0 {
            AREAS[position + 1..].to_vec()
        } else {
            AREAS[..position].iter().rev().copied().collect()
        };
        for area in others {
            if let Some(entry) = neighbour(&self.entries(area), "", delta) {
                self.move_to(area, entry);
                return;
            }
        }
    }

    pub(super) fn expand_selected(&self, expanded: bool) {
        let Some(cursor) = self.cursor() else {
            return;
        };
        let entries = self.entries(cursor.area);
        let Some(entry) = entries.iter().find(|entry| entry.key == cursor.path) else {
            return;
        };
        if entry.folder && entry.expanded != expanded {
            self.toggle_folder(cursor.area, cursor.path);
        } else if !expanded {
            if let Some(parent) = parent_folder(&entries, &cursor.path) {
                self.move_to(cursor.area, parent);
            }
        } else if entry.folder {
            self.move_selection(1);
        }
    }

    pub(super) fn toggle_folder(&self, area: ChangeArea, key: String) {
        {
            let mut state = self.state.borrow_mut();
            let collapsed = state.collapsed.entry(area).or_default();
            if !collapsed.remove(&key) {
                collapsed.insert(key.clone());
            }
            state.folder = Some(Selected { area, path: key });
        }
        self.refresh_lists();
        self.refresh_selection();
    }

    pub(super) fn toggle_selected(&self) {
        let folder = self.state.borrow().folder.clone();
        if let Some(folder) = folder {
            self.folder_action(folder.area, &folder.path, toggle_action(folder.area));
        } else if let Some(selected) = self.selected() {
            self.file_action(toggle_action(selected.area));
        }
    }

    pub(super) fn discard_selected(&self) {
        let is_file = self.state.borrow().folder.is_none();
        if is_file
            && self
                .selected()
                .is_some_and(|selected| selected.area != ChangeArea::Conflicted)
        {
            self.file_action(FileAction::Discard);
        }
    }
}

fn contains(entries: &[ListEntry], key: &str) -> bool {
    entries.iter().any(|entry| entry.key == key)
}
