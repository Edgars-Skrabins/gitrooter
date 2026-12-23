use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

use gitrooter_store::{AddedRepository, RepositoryRegistry};
use jiff::Timestamp;
use slint::{Model, ModelRc, SharedString, VecModel};
use uuid::Uuid;

use super::launcher_handle::LauncherHandle;
use super::local_repository::{initialize, load_details, repository_root};
use super::path_display::notice_path;
use super::repository_rows::{
    RepositoryDetails, RepositoryItem, RepositoryRow, RepositorySummary, repository_rows,
};
use crate::tasks::spawn_ui_task;
use crate::windows::system_open::open_folder;
use crate::{LauncherRepositoryRow, LauncherWindow, Tone};

const DETAILS_BATCH: usize = 32;

impl LauncherHandle {
    pub fn reload_repositories(&self, window: &LauncherWindow) {
        let summaries: Vec<RepositorySummary> = self
            .registry()
            .list()
            .into_iter()
            .map(RepositorySummary::from)
            .collect();
        let pending: Vec<(Uuid, PathBuf)> = {
            let mut state = self.state();
            state.repositories = summaries;
            let details = state.details.clone();
            state
                .repositories
                .iter()
                .filter(|repository| {
                    details
                        .get(&repository.id)
                        .is_none_or(|known| known.missing)
                })
                .map(|repository| (repository.id, repository.path.clone()))
                .collect()
        };
        self.render_repositories(window);
        self.load_details(pending);
    }

    pub fn refresh_all_details(&self) {
        let all: Vec<(Uuid, PathBuf)> = self
            .state()
            .repositories
            .iter()
            .map(|repository| (repository.id, repository.path.clone()))
            .collect();
        self.load_details(all);
    }

    pub fn render_repositories(&self, window: &LauncherWindow) {
        let selected = selected_id(window);
        let (rows, count) = {
            let state = self.state();
            (
                repository_rows(
                    &state.repositories,
                    &state.details,
                    &state.query,
                    state.path_chars,
                    Timestamp::now(),
                ),
                state.repositories.len(),
            )
        };
        let rows: Vec<LauncherRepositoryRow> = rows.iter().map(view_row).collect();
        let index = selected
            .and_then(|id| rows.iter().position(|row| row.id == id))
            .map_or(-1, to_index);
        window.set_repository_rows(ModelRc::new(VecModel::from(rows)));
        window.set_repository_count(to_index(count));
        window.set_selected_index(index);
    }

    pub fn set_query(&self, window: &LauncherWindow, query: &str) {
        self.state().query = query.to_string();
        self.render_repositories(window);
    }

    pub fn set_path_chars(&self, window: &LauncherWindow, chars: usize) {
        let chars = chars.max(1);
        if std::mem::replace(&mut self.state().path_chars, chars) != chars {
            self.render_repositories(window);
        }
    }

    pub fn reveal(&self, window: &LauncherWindow, id: Uuid) {
        let id = SharedString::from(id.to_string());
        if find_row(window, &id).is_none() {
            self.state().query.clear();
            window.set_repository_query(SharedString::new());
            self.render_repositories(window);
        }
        if let Some(index) = find_row(window, &id) {
            window.invoke_reveal_repository(to_index(index));
        }
    }

    pub fn path_of(&self, id: Uuid) -> Option<PathBuf> {
        self.state()
            .repositories
            .iter()
            .find(|repository| repository.id == id)
            .map(|repository| repository.path.clone())
    }

    pub fn toggle_pin(&self, id: Uuid) {
        self.update_registry(
            move |registry| {
                let pinned = registry.get(id).is_some_and(|entry| entry.pinned);
                registry.set_pinned(id, !pinned)
            },
            move |launcher, window, result| match result {
                Ok(()) => launcher.reload_repositories(window),
                Err(error) => {
                    launcher.notify(Tone::Danger, "Could not update the repository", &error)
                }
            },
        );
    }

    pub fn move_in_group(&self, id: Uuid, neighbour: Uuid, after: bool) {
        self.update_registry(
            move |registry| registry.move_in_group(id, neighbour, after),
            move |launcher, window, result| match result {
                Ok(()) => {
                    launcher.reload_repositories(window);
                    launcher.reveal(window, id);
                }
                Err(error) => {
                    launcher.notify(Tone::Danger, "Could not move the repository", &error)
                }
            },
        );
    }

    pub fn set_group(&self, id: Uuid, group: &str) {
        let group = group.to_owned();
        self.update_registry(
            move |registry| registry.set_group(id, Some(&group)),
            move |launcher, window, result| match result {
                Ok(()) => {
                    launcher.reload_repositories(window);
                    launcher.reveal(window, id);
                }
                Err(error) => launcher.notify(Tone::Danger, "Could not set the group", &error),
            },
        );
    }

    pub fn remove(&self, id: Uuid) {
        self.update_registry(
            move |registry| registry.remove(id),
            move |launcher, window, result| match result {
                Ok(entry) => {
                    launcher.state().details.remove(&id);
                    launcher.reload_repositories(window);
                    launcher.notify(
                        Tone::Success,
                        &format!("Removed {} from the list", entry.display_name),
                        "The folder on disk was not changed.",
                    );
                }
                Err(error) => {
                    launcher.notify(Tone::Danger, "Could not remove the repository", &error)
                }
            },
        );
    }

    fn update_registry<T, E>(
        &self,
        change: impl FnOnce(&mut RepositoryRegistry) -> Result<T, E> + Send + 'static,
        apply: impl FnOnce(&LauncherHandle, &LauncherWindow, Result<T, String>) + 'static,
    ) where
        T: Send + 'static,
        E: std::fmt::Display,
    {
        let registry = Arc::clone(&self.registry);
        let launcher = self.clone();
        spawn_ui_task(
            &self.runtime,
            self.window.clone(),
            move || {
                let mut registry = registry.lock().unwrap_or_else(PoisonError::into_inner);
                change(&mut registry).map_err(|error| error.to_string())
            },
            move |window, result| apply(&launcher, &window, result),
        );
    }

    pub fn open_folder(&self, id: Uuid) {
        let Some(path) = self.path_of(id) else {
            return;
        };
        if let Err(error) = open_folder(&path) {
            self.notify(
                Tone::Danger,
                "Could not open the folder",
                &error.to_string(),
            );
        }
    }

    pub fn add_local(&self, path: PathBuf) {
        let git = self.git.clone();
        let launcher = self.clone();
        spawn_ui_task(
            &self.runtime,
            self.window.clone(),
            move || repository_root(&path, &git).map_err(|error| (path, error)),
            move |window, root| match root {
                Ok(root) => {
                    launcher.register(&window, &root);
                }
                Err((path, error)) => {
                    tracing::info!(%error, path = %path.display(), "not a repository");
                    launcher.notify(
                        Tone::Danger,
                        "Not a Git repository",
                        &format!("{} is not inside a Git repository.", notice_path(&path)),
                    );
                }
            },
        );
    }

    pub fn create_repository(&self, path: PathBuf) {
        let git = self.git.clone();
        let launcher = self.clone();
        spawn_ui_task(
            &self.runtime,
            self.window.clone(),
            move || initialize(&path, &git),
            move |window, root| match root {
                Ok(root) => {
                    if let Some(id) = launcher.register(&window, &root) {
                        window.invoke_open_repository(SharedString::from(id.to_string()));
                    }
                }
                Err(error) => launcher.notify(
                    Tone::Danger,
                    "Could not create the repository",
                    &error.to_string(),
                ),
            },
        );
    }

    pub fn locate(&self, id: Uuid, path: PathBuf) {
        let git = self.git.clone();
        let launcher = self.clone();
        spawn_ui_task(
            &self.runtime,
            self.window.clone(),
            move || repository_root(&path, &git).map_err(|_| path),
            move |window, root| match root {
                Ok(root) => launcher.relocate(&window, id, &root),
                Err(path) => launcher.notify(
                    Tone::Danger,
                    "Not a Git repository",
                    &format!("{} is not inside a Git repository.", notice_path(&path)),
                ),
            },
        );
    }

    fn relocate(&self, window: &LauncherWindow, id: Uuid, root: &Path) {
        let result = self.registry().relocate(id, root);
        match result {
            Ok(AddedRepository::New(entry)) => {
                self.state().details.remove(&id);
                self.reload_repositories(window);
                self.reveal(window, entry.id);
                self.notify(
                    Tone::Success,
                    &format!("Found {}", entry.display_name),
                    &notice_path(&entry.path),
                );
            }
            Ok(AddedRepository::Existing(entry)) => {
                self.reveal(window, entry.id);
                self.notify(
                    Tone::Info,
                    &format!("{} is already in the list", entry.display_name),
                    "Remove the missing entry if you no longer need it.",
                );
            }
            Err(error) => self.notify(
                Tone::Danger,
                "Could not update the repository",
                &error.to_string(),
            ),
        }
    }

    fn register(&self, window: &LauncherWindow, root: &Path) -> Option<Uuid> {
        let result = self.registry().add(root);
        match result {
            Ok(AddedRepository::New(entry)) => {
                self.reload_repositories(window);
                self.reveal(window, entry.id);
                self.notify(
                    Tone::Success,
                    &format!("Added {}", entry.display_name),
                    &notice_path(&entry.path),
                );
                Some(entry.id)
            }
            Ok(AddedRepository::Existing(entry)) => {
                self.reveal(window, entry.id);
                self.notify(
                    Tone::Info,
                    &format!("{} is already in the list", entry.display_name),
                    &notice_path(&entry.path),
                );
                Some(entry.id)
            }
            Err(error) => {
                self.notify(
                    Tone::Danger,
                    "Could not add the repository",
                    &error.to_string(),
                );
                None
            }
        }
    }

    fn load_details(&self, pending: Vec<(Uuid, PathBuf)>) {
        for batch in pending.chunks(DETAILS_BATCH) {
            let batch = batch.to_vec();
            let git = self.git.clone();
            let launcher = self.clone();
            spawn_ui_task(
                &self.runtime,
                self.window.clone(),
                move || {
                    batch
                        .into_iter()
                        .map(|(id, path)| {
                            let details = load_details(&path, &git);
                            (id, path, details)
                        })
                        .collect::<Vec<_>>()
                },
                move |window, loaded| launcher.apply_details(&window, loaded),
            );
        }
    }

    fn apply_details(
        &self,
        window: &LauncherWindow,
        loaded: Vec<(Uuid, PathBuf, RepositoryDetails)>,
    ) {
        let loaded = {
            let mut state = self.state();
            let loaded = current_details(&state.repositories, loaded);
            state.details.extend(loaded.iter().cloned());
            loaded
        };
        let rows = window.get_repository_rows();
        for index in 0..rows.row_count() {
            let Some(mut row) = rows.row_data(index) else {
                continue;
            };
            let Some((_, details)) = loaded
                .iter()
                .find(|(id, _)| !row.header && row.id == id.to_string().as_str())
            else {
                continue;
            };
            apply_row_details(&mut row, Some(details));
            rows.set_row_data(index, row);
        }
    }
}

fn current_details(
    repositories: &[RepositorySummary],
    loaded: Vec<(Uuid, PathBuf, RepositoryDetails)>,
) -> Vec<(Uuid, RepositoryDetails)> {
    loaded
        .into_iter()
        .filter(|(id, path, _)| {
            repositories
                .iter()
                .any(|repository| repository.id == *id && repository.path == *path)
        })
        .map(|(id, _, details)| (id, details))
        .collect()
}

fn view_row(row: &RepositoryRow) -> LauncherRepositoryRow {
    match row {
        RepositoryRow::Header(title) => LauncherRepositoryRow {
            header: true,
            title: SharedString::from(title.to_uppercase()),
            ..LauncherRepositoryRow::default()
        },
        RepositoryRow::Group(name) => LauncherRepositoryRow {
            header: true,
            title: SharedString::from(name.to_uppercase()),
            group: SharedString::from(name.as_str()),
            ..LauncherRepositoryRow::default()
        },
        RepositoryRow::Item(item) => view_item(item),
    }
}

fn view_item(item: &RepositoryItem) -> LauncherRepositoryRow {
    let mut row = LauncherRepositoryRow {
        header: false,
        title: SharedString::from(item.name.as_str()),
        id: SharedString::from(item.id.to_string()),
        path: SharedString::from(item.path.as_str()),
        short_path: SharedString::from(item.short_path.as_str()),
        group: SharedString::from(item.group.as_deref().unwrap_or_default()),
        opened: SharedString::from(item.opened.as_str()),
        pinned: item.pinned,
        group_first: item.group_rows.map_or(0, |(first, _)| to_index(first)),
        group_last: item.group_rows.map_or(0, |(_, last)| to_index(last)),
        ..LauncherRepositoryRow::default()
    };
    apply_row_details(&mut row, item.details.as_ref());
    row
}

fn apply_row_details(row: &mut LauncherRepositoryRow, details: Option<&RepositoryDetails>) {
    row.loaded = details.is_some();
    row.missing = details.is_some_and(|details| details.missing);
    row.branch = SharedString::from(
        details
            .and_then(|details| details.branch.as_deref())
            .unwrap_or_default(),
    );
    row.worktrees = details.map_or(0, |details| to_index(details.worktrees));
}

fn selected_id(window: &LauncherWindow) -> Option<SharedString> {
    let index = usize::try_from(window.get_selected_index()).ok()?;
    let row = window.get_repository_rows().row_data(index)?;
    (!row.header).then_some(row.id)
}

fn find_row(window: &LauncherWindow, id: &SharedString) -> Option<usize> {
    let rows = window.get_repository_rows();
    (0..rows.row_count()).find(|index| {
        rows.row_data(*index)
            .is_some_and(|row| !row.header && row.id == *id)
    })
}

fn to_index(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(id: Uuid, path: &str) -> RepositorySummary {
        RepositorySummary {
            id,
            name: "repo".to_owned(),
            path: PathBuf::from(path),
            group: None,
            group_position: None,
            pinned: false,
            last_opened: None,
        }
    }

    fn details(missing: bool) -> RepositoryDetails {
        RepositoryDetails {
            branch: None,
            worktrees: 0,
            missing,
        }
    }

    #[test]
    fn details_for_a_relocated_repository_are_dropped() {
        let moved = Uuid::new_v4();
        let kept = Uuid::new_v4();
        let repositories = [summary(moved, "new"), summary(kept, "same")];
        let loaded = vec![
            (moved, PathBuf::from("old"), details(true)),
            (kept, PathBuf::from("same"), details(false)),
            (Uuid::new_v4(), PathBuf::from("removed"), details(false)),
        ];
        assert_eq!(
            current_details(&repositories, loaded),
            vec![(kept, details(false))]
        );
    }
}
