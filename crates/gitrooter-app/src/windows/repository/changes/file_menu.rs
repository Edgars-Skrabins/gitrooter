use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::ConflictSide;
use slint::{Image, Model, ModelRc, SharedString, VecModel};

use crate::FileViewMode;
use crate::windows::repository::changes::external_tool::{Tool, run_tool};
use crate::windows::repository::changes::file_action::{
    FileAction, MenuItem, menu_items, toggle_action,
};
use crate::windows::repository::changes::file_list::{
    ChangeArea, ChangeStatus, ConflictSides, FileChange,
};
use crate::windows::repository::changes::ignore::{
    append_pattern, extension_pattern, file_pattern,
};
use crate::windows::repository::changes::{ChangesView, MenuTarget, global};
use crate::windows::repository::files::FileTarget;
use crate::windows::repository::{Confirmation, ReloadKind, RepositoryController};
use crate::windows::system_open::open_folder;
use crate::{ChangesRow, MenuEntry};

impl ChangesView {
    pub(super) fn context_requested(
        &self,
        controller: &Rc<RepositoryController>,
        area: ChangeArea,
        row: &ChangesRow,
    ) {
        let target = MenuTarget {
            area,
            key: row.key.to_string(),
            folder: row.folder,
        };
        let items = if row.folder {
            let action = toggle_action(area);
            let text = match action {
                FileAction::Stage => "Stage folder",
                _ => "Unstage folder",
            };
            vec![MenuItem::Action {
                action,
                text: text.to_owned(),
                shortcut: None,
            }]
        } else {
            self.select(controller, area, target.key.clone());
            let state = self.state.borrow();
            match state.lists.find(area, &target.key) {
                Some(file) => menu_items(area, file),
                None => Vec::new(),
            }
        };
        self.state.borrow_mut().menu_target = Some(target);
        global(controller).set_menu_entries(menu_entries(&items));
    }

    pub(super) fn menu_activated(
        &self,
        controller: &Rc<RepositoryController>,
        id: &str,
    ) -> Option<String> {
        let target = self.state.borrow_mut().menu_target.take()?;
        let action = FileAction::from_id(id)?;
        if target.folder {
            let paths: Vec<String> = self
                .state
                .borrow()
                .lists
                .list(target.area)
                .iter()
                .filter(|file| file.path.starts_with(&target.key))
                .flat_map(|file| file_paths(file, target.area))
                .collect();
            match action {
                FileAction::Stage => controller
                    .workspace
                    .run_index_action("Stage folder", move |git| {
                        git.repository().stage_paths(&paths)
                    }),
                FileAction::Unstage => controller
                    .workspace
                    .run_index_action("Unstage folder", move |git| {
                        git.repository().unstage_paths(&paths)
                    }),
                _ => {}
            }
            return None;
        }
        self.select(controller, target.area, target.key);
        self.file_action(controller, action)
    }

    pub(super) fn file_action(
        &self,
        controller: &Rc<RepositoryController>,
        action: FileAction,
    ) -> Option<String> {
        let (area, file) = self.selected_file()?;
        let work_dir = controller.workspace.work_dir();
        let full_path = absolute(&work_dir, &file.path);
        let path = file.path.clone();
        let paths = file_paths(&file, area);
        match action {
            FileAction::Stage => controller
                .workspace
                .run_index_action("Stage", move |git| git.repository().stage_paths(&paths)),
            FileAction::Unstage => controller
                .workspace
                .run_index_action("Unstage", move |git| git.repository().unstage_paths(&paths)),
            FileAction::Discard => self.discard(controller, area, &file, paths),
            FileAction::IgnoreFile => self.ignore(controller, &work_dir, file_pattern(&path)),
            FileAction::IgnoreExtension => {
                if let Some(pattern) = extension_pattern(&path) {
                    self.ignore(controller, &work_dir, pattern);
                }
            }
            FileAction::Open => controller.workspace.open_file(&full_path),
            FileAction::ShowInFolder => {
                let folder = full_path.parent().unwrap_or(&work_dir).to_path_buf();
                show_folder(controller, &folder);
            }
            FileAction::CopyPath => return Some(path),
            FileAction::DiffTool => run_external(
                controller,
                work_dir,
                Tool::Diff {
                    staged: area == ChangeArea::Staged,
                },
                path,
                "Could not open the diff tool",
            ),
            FileAction::UseOurs | FileAction::UseTheirs => {
                let sides = conflict_sides(controller, &path);
                let (side, name, exists) = if action == FileAction::UseOurs {
                    (ConflictSide::Ours, "ours", sides.ours)
                } else {
                    (ConflictSide::Theirs, "theirs", sides.theirs)
                };
                controller.confirm(side_confirmation(&path, name, exists), move |controller| {
                    controller
                        .workspace
                        .run_git_action(format!("Use {name}"), move |git| {
                            git.repository().resolve_with(&path, side)
                        });
                });
            }
            FileAction::MarkResolved => {
                if !self.conflicts.save(controller, &path) {
                    mark_resolved(controller, path);
                }
            }
            FileAction::History | FileAction::Blame => {
                let mode = if action == FileAction::Blame {
                    FileViewMode::Blame
                } else {
                    FileViewMode::History
                };
                controller
                    .files
                    .show(FileTarget::working_copy(&work_dir, path), mode);
            }
            FileAction::MergeTool => run_external(
                controller,
                work_dir,
                Tool::Merge,
                path,
                "Could not open the merge tool",
            ),
        }
        None
    }

    fn discard(
        &self,
        controller: &Rc<RepositoryController>,
        area: ChangeArea,
        file: &FileChange,
        paths: Vec<String>,
    ) {
        let message = discard_message(area, file);
        controller.confirm(
            Confirmation {
                title: "Discard changes?".to_owned(),
                message,
                confirm_text: "Discard".to_owned(),
                danger: true,
            },
            move |controller| {
                controller
                    .workspace
                    .run_index_action("Discard changes", move |git| {
                        if area == ChangeArea::Staged {
                            git.repository().unstage_paths(&paths)?;
                        }
                        git.repository().discard_paths(&paths)
                    });
            },
        );
    }

    fn ignore(&self, controller: &Rc<RepositoryController>, work_dir: &Path, pattern: String) {
        match append_pattern(work_dir, &pattern) {
            Ok(true) => controller
                .workspace
                .toasts
                .success("Ignored", &format!("Added {pattern} to .gitignore.")),
            Ok(false) => controller.workspace.toasts.info(
                "Already ignored",
                &format!("{pattern} is already in .gitignore."),
            ),
            Err(error) => controller.workspace.toasts.error(
                "Could not update .gitignore",
                &error.to_string(),
                "",
            ),
        }
        controller.reload(ReloadKind::Status);
    }

    pub(super) fn stage_all(&self, controller: &Rc<RepositoryController>) {
        let (conflicted, paths) = {
            let state = self.state.borrow();
            let paths: Vec<String> = state
                .lists
                .unstaged
                .iter()
                .map(|file| file.path.clone())
                .collect();
            (!state.lists.conflicted.is_empty(), paths)
        };
        if conflicted {
            controller
                .workspace
                .run_index_action("Stage all", move |git| git.repository().stage_paths(&paths));
        } else {
            controller
                .workspace
                .run_index_action("Stage all", |git| git.repository().stage_all());
        }
    }
}

pub(super) fn conflict_sides(controller: &Rc<RepositoryController>, path: &str) -> ConflictSides {
    controller
        .workspace
        .snapshot()
        .status
        .as_ref()
        .and_then(|status| status.files.iter().find(|file| file.path == path))
        .map_or(
            ConflictSides {
                ours: true,
                theirs: true,
            },
            ConflictSides::of,
        )
}

fn side_confirmation(path: &str, name: &str, exists: bool) -> Confirmation {
    if exists {
        return Confirmation {
            title: format!("Use {name}?"),
            message: format!(
                "Replace {path} with the version from “{name}” and mark it resolved? Edits made to the conflicted file are lost."
            ),
            confirm_text: format!("Use {name}"),
            danger: true,
        };
    }
    Confirmation {
        title: format!("Delete {path}?"),
        message: format!(
            "“{name}” does not have this file, so using that side deletes {path} and marks the conflict resolved."
        ),
        confirm_text: "Delete file".to_owned(),
        danger: true,
    }
}

fn mark_resolved(controller: &Rc<RepositoryController>, path: String) {
    let repository = Arc::clone(&controller.workspace.repository);
    let checked = path.clone();
    let weak = Rc::downgrade(controller);
    controller.workspace.spawn(
        move || repository.has_conflict_markers(&checked),
        move |result| {
            let Some(controller) = weak.upgrade() else {
                return;
            };
            if !matches!(result, Ok(false)) {
                let message = match result {
                    Err(error) => format!("{path} could not be checked for conflict markers: {error}"),
                    _ => format!(
                        "{path} still contains conflict markers such as <<<<<<<. They would become part of the commit."
                    ),
                };
                controller.confirm(
                    Confirmation {
                        title: "Mark as resolved anyway?".to_owned(),
                        message,
                        confirm_text: "Mark resolved".to_owned(),
                        danger: true,
                    },
                    move |controller| run_mark_resolved(controller, path),
                );
                return;
            }
            run_mark_resolved(&controller, path);
        },
    );
}

fn run_mark_resolved(controller: &Rc<RepositoryController>, path: String) {
    controller
        .workspace
        .run_git_action("Mark resolved", move |git| {
            git.repository().mark_resolved(&path)
        });
}

pub(super) fn file_actions(area: ChangeArea) -> Vec<(&'static str, String, bool)> {
    match area {
        ChangeArea::Unstaged => vec![
            (FileAction::Stage.id(), "Stage file".to_owned(), false),
            (FileAction::Discard.id(), "Discard…".to_owned(), true),
        ],
        ChangeArea::Staged => vec![(FileAction::Unstage.id(), "Unstage file".to_owned(), false)],
        ChangeArea::Conflicted => vec![(
            FileAction::MarkResolved.id(),
            "Mark resolved".to_owned(),
            false,
        )],
    }
}

fn file_paths(file: &FileChange, area: ChangeArea) -> Vec<String> {
    let mut paths = vec![file.path.clone()];
    if area == ChangeArea::Staged
        && let Some(original) = &file.original_path
    {
        paths.push(original.clone());
    }
    paths
}

fn discard_message(area: ChangeArea, file: &FileChange) -> String {
    let path = &file.path;
    match (area, file.status) {
        (ChangeArea::Unstaged, ChangeStatus::Untracked) => {
            format!("Delete {path}? The file is not tracked by Git and cannot be recovered.")
        }
        (ChangeArea::Unstaged, ChangeStatus::Added | ChangeStatus::Renamed) => format!(
            "Delete {path}? Only its name was added to Git, not its contents, so the file cannot be recovered."
        ),
        (ChangeArea::Staged, _) => {
            format!("Discard all changes to {path}, staged and unstaged? This cannot be undone.")
        }
        _ => format!("Discard the unstaged changes to {path}? This cannot be undone."),
    }
}

fn menu_entries(items: &[MenuItem]) -> ModelRc<MenuEntry> {
    let entries: Vec<MenuEntry> = items
        .iter()
        .map(|item| match item {
            MenuItem::Action {
                action,
                text,
                shortcut,
            } => MenuEntry {
                id: action.id().into(),
                text: text.as_str().into(),
                icon: Image::default(),
                shortcut: ModelRc::from(Rc::new(VecModel::from(
                    shortcut
                        .iter()
                        .map(|key| SharedString::from(*key))
                        .collect::<Vec<_>>(),
                )) as Rc<dyn Model<Data = SharedString>>),
                disabled: false,
                danger: action.is_destructive(),
                separator: false,
            },
            MenuItem::Separator => MenuEntry {
                separator: true,
                ..MenuEntry::default()
            },
        })
        .collect();
    ModelRc::from(Rc::new(VecModel::from(entries)) as Rc<dyn Model<Data = MenuEntry>>)
}

fn absolute(work_dir: &Path, path: &str) -> PathBuf {
    path.split('/')
        .filter(|part| !part.is_empty())
        .fold(work_dir.to_path_buf(), |full, part| full.join(part))
}

fn show_folder(controller: &Rc<RepositoryController>, folder: &Path) {
    if let Err(error) = open_folder(folder) {
        controller
            .workspace
            .toasts
            .error("Could not open the folder", &error.to_string(), "");
    }
}

fn run_external(
    controller: &Rc<RepositoryController>,
    work_dir: PathBuf,
    tool: Tool,
    path: String,
    title: &'static str,
) {
    let repository = Arc::clone(&controller.workspace.repository);
    let weak = Rc::downgrade(controller);
    controller.workspace.spawn(
        move || run_tool(&repository, &work_dir, tool, &path),
        move |result| {
            let Some(controller) = weak.upgrade() else {
                return;
            };
            if let Err(failure) = result {
                controller
                    .workspace
                    .toasts
                    .error(title, &failure.message, &failure.details);
            }
            controller.reload(ReloadKind::Status);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_areas_to_file_buttons_and_paths() {
        let ids: Vec<&str> = file_actions(ChangeArea::Unstaged)
            .iter()
            .map(|(id, _, _)| *id)
            .collect();
        assert_eq!(ids, ["stage", "discard"]);
        assert_eq!(file_actions(ChangeArea::Staged)[0].0, "unstage");
        assert_eq!(file_actions(ChangeArea::Conflicted)[0].0, "mark-resolved");
        let renamed = FileChange {
            path: "new.txt".to_owned(),
            original_path: Some("old.txt".to_owned()),
            status: ChangeStatus::Renamed,
        };
        assert_eq!(
            file_paths(&renamed, ChangeArea::Staged),
            ["new.txt", "old.txt"]
        );
        assert_eq!(file_paths(&renamed, ChangeArea::Unstaged), ["new.txt"]);
    }

    #[test]
    fn discarding_files_git_has_no_contents_of_warns_about_losing_them() {
        let message = |area, status| {
            discard_message(
                area,
                &FileChange {
                    path: "new.txt".to_owned(),
                    original_path: None,
                    status,
                },
            )
        };
        for status in [
            ChangeStatus::Untracked,
            ChangeStatus::Added,
            ChangeStatus::Renamed,
        ] {
            let text = message(ChangeArea::Unstaged, status);
            assert!(text.starts_with("Delete new.txt?"), "{text}");
            assert!(text.contains("cannot be recovered"), "{text}");
        }
        assert!(message(ChangeArea::Unstaged, ChangeStatus::Modified).contains("unstaged changes"));
        assert!(message(ChangeArea::Staged, ChangeStatus::Added).contains("staged and unstaged"));
    }
}
