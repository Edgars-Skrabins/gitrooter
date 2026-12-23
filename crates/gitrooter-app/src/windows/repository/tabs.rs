use std::rc::Rc;
use std::sync::PoisonError;

use gitrooter_store::RepositoryEntry;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use uuid::Uuid;

use crate::app_context::{AppContext, FolderMissing, UntrustedPrograms};
use crate::model_index::{count, index};
use crate::tab_window::TabWindow;
use crate::trust_question::{TRUST_TEXT, trust_message, trust_title};
use crate::windows::file_picker::pick_folder;
use crate::windows::repository::branches::{first_choice, next_choice};
use crate::windows::repository::handlers::{handler0, handler1};
use crate::windows::repository::{Confirmation, RepositoryController};
use crate::{RepositoryTabsState, SwitcherRow};

const PINNED: &str = "Pinned";
const RECENT: &str = "Recent";

fn heading(text: &str) -> SwitcherRow {
    SwitcherRow {
        text: text.into(),
        heading: true,
        ..SwitcherRow::default()
    }
}

fn picker_rows(entries: &[RepositoryEntry], open: &[Uuid], filter: &str) -> Vec<SwitcherRow> {
    let filter = filter.trim().to_lowercase();
    let mut shown: Vec<&RepositoryEntry> = entries
        .iter()
        .filter(|entry| !open.contains(&entry.id))
        .filter(|entry| {
            entry.display_name.to_lowercase().contains(&filter)
                || entry
                    .path
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&filter)
        })
        .collect();
    shown.sort_by_key(|entry| std::cmp::Reverse(entry.last_opened));
    let mut rows = Vec::new();
    for (title, pinned) in [(PINNED, true), (RECENT, false)] {
        let mut group = shown
            .iter()
            .filter(|entry| entry.pinned == pinned)
            .peekable();
        if group.peek().is_some() {
            rows.push(heading(title));
            rows.extend(group.map(|entry| SwitcherRow {
                id: entry.id.to_string().into(),
                text: entry.display_name.as_str().into(),
                detail: parent_text(entry).into(),
                ..SwitcherRow::default()
            }));
        }
    }
    rows
}

fn parent_text(entry: &RepositoryEntry) -> String {
    entry
        .path
        .parent()
        .map(|parent| parent.display().to_string())
        .unwrap_or_default()
}

fn group_note(entries: &[RepositoryEntry], members: &[Uuid], name: &str) -> String {
    let name = name.trim();
    let same = |group: &str| group.to_lowercase() == name.to_lowercase();
    if name.is_empty() {
        return String::new();
    }
    let mut lines: Vec<String> = entries
        .iter()
        .filter(|entry| members.contains(&entry.id))
        .filter_map(|entry| {
            let group = entry.group.as_deref().filter(|group| !same(group))?;
            Some(format!("{} leaves the group {group}.", entry.display_name))
        })
        .collect();
    let dropped = entries
        .iter()
        .filter(|entry| entry.group.as_deref().is_some_and(same) && !members.contains(&entry.id))
        .count();
    if dropped > 0 {
        lines.push(format!(
            "{name} exists already. {} not open here will leave it.",
            if dropped == 1 {
                "1 repository".to_owned()
            } else {
                format!("{dropped} repositories")
            }
        ));
    }
    lines.join("\n")
}

impl RepositoryController {
    fn tabs_ui(&self) -> RepositoryTabsState<'_> {
        self.workspace.window.global::<RepositoryTabsState>()
    }

    fn with_tab_window(&self, action: impl FnOnce(&Rc<AppContext>, &Rc<TabWindow>)) {
        if let Some(context) = self.workspace.context()
            && let Some(window) = context.tab_window(self.id())
        {
            action(&context, &window);
        }
    }

    pub(super) fn bind_tabs(self: &Rc<Self>) {
        let this = &Rc::downgrade(self);
        let ui = self.tabs_ui();
        ui.on_chosen(handler1(this, |controller, position: i32| {
            controller.with_tab_window(|_, window| window.select(index(position)));
        }));
        ui.on_stepped(handler1(this, |controller, delta: i32| {
            controller.with_tab_window(|_, window| window.step(delta));
        }));
        ui.on_closed(handler1(this, |controller, id: SharedString| {
            if let (Some(context), Ok(id)) = (controller.workspace.context(), id.parse()) {
                context.close_tab(id);
            }
        }));
        ui.on_picker_opened(handler0(this, |controller| controller.fill_picker("")));
        ui.on_filter_edited(handler1(this, |controller, text: SharedString| {
            controller.fill_picker(&text);
        }));
        ui.on_moved(handler1(this, |controller, delta: i32| {
            let ui = controller.tabs_ui();
            let rows: Vec<SwitcherRow> = ui.get_choices().iter().collect();
            if let Some(next) = next_choice(&rows, index(ui.get_choice()), delta > 0) {
                ui.set_choice(count(next));
            }
        }));
        ui.on_picked(handler1(this, |controller, id: SharedString| {
            let entry = controller
                .registered_entries()
                .into_iter()
                .find(|entry| entry.id.to_string() == id.as_str());
            if let Some(entry) = entry {
                controller.with_tab_window(|context, window| {
                    context.open_in_tab(&entry.path, window);
                });
            }
        }));
        ui.on_folder_requested(handler0(this, |controller| {
            let weak = Rc::downgrade(controller);
            pick_folder("Open a repository in a tab", None, move |path| {
                if let Some(controller) = weak.upgrade() {
                    controller.with_tab_window(|context, window| {
                        context.open_in_tab(&path, window);
                    });
                }
            });
        }));
        ui.on_group_name_edited(handler1(this, |controller, name: SharedString| {
            controller.show_group_note(&name);
        }));
        ui.on_group_saved(handler1(this, |controller, name: SharedString| {
            controller.save_group(&name);
        }));
    }

    fn registered_entries(&self) -> Vec<RepositoryEntry> {
        self.workspace
            .context()
            .map(|context| {
                context
                    .registry()
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .list()
                    .into_iter()
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    fn open_tab_ids(&self) -> Vec<Uuid> {
        let mut ids = Vec::new();
        self.with_tab_window(|_, window| {
            ids = window
                .controllers()
                .iter()
                .map(|controller| controller.id())
                .collect();
        });
        ids
    }

    fn fill_picker(&self, filter: &str) {
        let rows = picker_rows(&self.registered_entries(), &self.open_tab_ids(), filter);
        let ui = self.tabs_ui();
        ui.set_choice(first_choice(&rows).map_or(-1, count));
        ui.set_choices(ModelRc::new(VecModel::from(rows)));
    }

    pub(super) fn open_save_group(&self) {
        let ui = self.tabs_ui();
        let group = self
            .registered_entries()
            .into_iter()
            .find(|entry| entry.id == self.id())
            .and_then(|entry| entry.group)
            .unwrap_or_default();
        ui.set_group_name(group.as_str().into());
        self.show_group_note(&group);
        ui.set_group_shown(true);
    }

    fn show_group_note(&self, name: &str) {
        let note = group_note(&self.registered_entries(), &self.open_tab_ids(), name);
        self.tabs_ui().set_group_note(note.into());
    }

    fn save_group(self: &Rc<Self>, name: &str) {
        let Some(context) = self.workspace.context() else {
            return;
        };
        let name = name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let members = self.open_tab_ids();
        let registry = std::sync::Arc::clone(context.registry());
        let weak = Rc::downgrade(self);
        self.tabs_ui().set_group_shown(false);
        self.workspace.spawn(
            move || {
                let mut registry = registry.lock().unwrap_or_else(PoisonError::into_inner);
                registry.save_group(&name, &members).map(|()| name)
            },
            move |saved| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };
                let toasts = &controller.workspace.toasts;
                match saved {
                    Ok(name) => {
                        toasts.success(
                            &format!("Saved as {name}"),
                            "Open the group in the launcher to get these tabs back.",
                        );
                        if let Some(launcher) =
                            controller.workspace.context().and_then(|c| c.launcher())
                        {
                            launcher.repositories_changed();
                        }
                    }
                    Err(error) => {
                        toasts.error("Could not save the group", &error.to_string(), "");
                    }
                }
            },
        );
    }

    pub fn report_open_failure(self: &Rc<Self>, error: &anyhow::Error) {
        if let Some(untrusted) = error.downcast_ref::<UntrustedPrograms>() {
            let untrusted = untrusted.clone();
            let controller = Rc::downgrade(self);
            self.workspace.ask(
                Confirmation {
                    title: trust_title(&untrusted.path),
                    message: trust_message(&untrusted.programs),
                    confirm_text: TRUST_TEXT.to_owned(),
                    danger: true,
                },
                move |_| {
                    if let Some(controller) = controller.upgrade() {
                        controller.with_tab_window(|context, window| {
                            context.trust_and_open_in_tab(untrusted, window);
                        });
                    }
                },
            );
            return;
        }
        let title = if error.downcast_ref::<FolderMissing>().is_some() {
            "Folder not found"
        } else {
            "Could not open the repository"
        };
        self.workspace.toasts.error(title, &error.to_string(), "");
    }
}

#[cfg(test)]
mod tests {
    use gitrooter_store::{RepositoryRegistry, StorePaths};
    use tempfile::TempDir;

    use super::*;

    fn entries(dir: &TempDir) -> Vec<RepositoryEntry> {
        let paths = StorePaths::new(dir.path().join("config"), dir.path().join("data"));
        let mut registry = RepositoryRegistry::load(&paths).unwrap().value;
        for name in ["acme", "beta", "gamma"] {
            let path = dir.path().join(name);
            std::fs::create_dir_all(&path).unwrap();
            let id = registry.add(&path).unwrap().entry().id;
            if name == "gamma" {
                registry.set_pinned(id, true).unwrap();
            }
            if name != "acme" {
                registry.set_group(id, Some("Old")).unwrap();
            }
        }
        let mut entries: Vec<RepositoryEntry> = registry.list().into_iter().cloned().collect();
        entries.sort_by(|left, right| left.display_name.cmp(&right.display_name));
        entries
    }

    #[test]
    fn the_picker_lists_pinned_repositories_first_and_leaves_out_open_ones() {
        let dir = TempDir::new().unwrap();
        let entries = entries(&dir);
        let texts = |open: &[Uuid], filter: &str| -> Vec<String> {
            picker_rows(&entries, open, filter)
                .into_iter()
                .map(|row| row.text.into())
                .collect()
        };
        assert_eq!(
            texts(&[entries[0].id], ""),
            [PINNED, "gamma", RECENT, "beta"]
        );
        assert!(texts(&[], "nowhere").is_empty());
    }

    #[test]
    fn saving_a_group_says_which_repositories_move() {
        let dir = TempDir::new().unwrap();
        let entries = entries(&dir);
        let members = [entries[0].id, entries[1].id];
        assert_eq!(group_note(&entries, &members, " "), "");
        assert_eq!(
            group_note(&entries, &members, "New"),
            "beta leaves the group Old."
        );
        assert_eq!(
            group_note(&entries, &members, "old"),
            "old exists already. 1 repository not open here will leave it."
        );
    }
}
