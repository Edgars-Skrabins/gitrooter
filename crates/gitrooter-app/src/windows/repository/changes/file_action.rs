use crate::windows::repository::changes::file_list::{ChangeArea, ChangeStatus, FileChange};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileAction {
    Stage,
    Unstage,
    Discard,
    IgnoreFile,
    IgnoreExtension,
    Open,
    ShowInFolder,
    CopyPath,
    DiffTool,
    UseOurs,
    UseTheirs,
    MarkResolved,
    MergeTool,
}

const ALL: [FileAction; 13] = [
    FileAction::Stage,
    FileAction::Unstage,
    FileAction::Discard,
    FileAction::IgnoreFile,
    FileAction::IgnoreExtension,
    FileAction::Open,
    FileAction::ShowInFolder,
    FileAction::CopyPath,
    FileAction::DiffTool,
    FileAction::UseOurs,
    FileAction::UseTheirs,
    FileAction::MarkResolved,
    FileAction::MergeTool,
];

impl FileAction {
    pub fn id(self) -> &'static str {
        match self {
            FileAction::Stage => "stage",
            FileAction::Unstage => "unstage",
            FileAction::Discard => "discard",
            FileAction::IgnoreFile => "ignore-file",
            FileAction::IgnoreExtension => "ignore-extension",
            FileAction::Open => "open",
            FileAction::ShowInFolder => "show-in-folder",
            FileAction::CopyPath => "copy-path",
            FileAction::DiffTool => "diff-tool",
            FileAction::UseOurs => "use-ours",
            FileAction::UseTheirs => "use-theirs",
            FileAction::MarkResolved => "mark-resolved",
            FileAction::MergeTool => "merge-tool",
        }
    }

    pub fn from_id(id: &str) -> Option<FileAction> {
        ALL.into_iter().find(|action| action.id() == id)
    }

    pub fn is_destructive(self) -> bool {
        matches!(
            self,
            FileAction::Discard | FileAction::UseOurs | FileAction::UseTheirs
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuItem {
    Action {
        action: FileAction,
        text: String,
        shortcut: Option<&'static str>,
    },
    Separator,
}

impl MenuItem {
    fn action(action: FileAction, text: impl Into<String>) -> MenuItem {
        MenuItem::Action {
            action,
            text: text.into(),
            shortcut: None,
        }
    }

    fn with_shortcut(action: FileAction, text: &str, shortcut: &'static str) -> MenuItem {
        MenuItem::Action {
            action,
            text: text.to_owned(),
            shortcut: Some(shortcut),
        }
    }
}

pub fn toggle_action(area: ChangeArea) -> FileAction {
    match area {
        ChangeArea::Unstaged => FileAction::Stage,
        ChangeArea::Staged => FileAction::Unstage,
        ChangeArea::Conflicted => FileAction::MarkResolved,
    }
}

pub fn menu_items(area: ChangeArea, file: &FileChange) -> Vec<MenuItem> {
    let mut items = match area {
        ChangeArea::Conflicted => vec![
            MenuItem::action(FileAction::UseOurs, "Use ours"),
            MenuItem::action(FileAction::UseTheirs, "Use theirs"),
            MenuItem::with_shortcut(FileAction::MarkResolved, "Mark resolved", "Space"),
            MenuItem::action(FileAction::MergeTool, "Open in merge tool"),
        ],
        ChangeArea::Unstaged => vec![
            MenuItem::with_shortcut(FileAction::Stage, "Stage", "Space"),
            MenuItem::with_shortcut(FileAction::Discard, "Discard changes…", "Delete"),
        ],
        ChangeArea::Staged => vec![
            MenuItem::with_shortcut(FileAction::Unstage, "Unstage", "Space"),
            MenuItem::with_shortcut(FileAction::Discard, "Discard changes…", "Delete"),
        ],
    };
    items.push(MenuItem::Separator);
    items.push(MenuItem::action(FileAction::IgnoreFile, "Ignore file"));
    if let Some(extension) = extension(&file.path) {
        items.push(MenuItem::action(
            FileAction::IgnoreExtension,
            format!("Ignore all .{extension} files"),
        ));
    }
    items.push(MenuItem::Separator);
    if file.status != ChangeStatus::Deleted {
        items.push(MenuItem::action(FileAction::Open, "Open file"));
    }
    items.push(MenuItem::action(FileAction::ShowInFolder, "Show in folder"));
    items.push(MenuItem::action(FileAction::CopyPath, "Copy path"));
    if area != ChangeArea::Conflicted && file.status != ChangeStatus::Untracked {
        items.push(MenuItem::action(
            FileAction::DiffTool,
            "Open in external diff tool",
        ));
    }
    items
}

pub fn extension(path: &str) -> Option<&str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let (stem, extension) = name.rsplit_once('.')?;
    (!stem.is_empty() && !extension.is_empty()).then_some(extension)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, status: ChangeStatus) -> FileChange {
        FileChange {
            path: path.to_owned(),
            original_path: None,
            status,
        }
    }

    fn actions(items: &[MenuItem]) -> Vec<FileAction> {
        items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { action, .. } => Some(*action),
                MenuItem::Separator => None,
            })
            .collect()
    }

    #[test]
    fn space_stages_unstaged_files_and_unstages_staged_ones() {
        assert_eq!(toggle_action(ChangeArea::Unstaged), FileAction::Stage);
        assert_eq!(toggle_action(ChangeArea::Staged), FileAction::Unstage);
        assert_eq!(
            toggle_action(ChangeArea::Conflicted),
            FileAction::MarkResolved
        );
    }

    #[test]
    fn action_ids_round_trip() {
        for action in ALL {
            assert_eq!(FileAction::from_id(action.id()), Some(action));
        }
        assert_eq!(FileAction::from_id("nope"), None);
        assert!(FileAction::Discard.is_destructive());
        assert!(!FileAction::Stage.is_destructive());
    }

    #[test]
    fn unstaged_menu_offers_staging_discarding_and_ignoring() {
        let items = menu_items(
            ChangeArea::Unstaged,
            &file("src/main.rs", ChangeStatus::Modified),
        );
        assert_eq!(
            actions(&items),
            vec![
                FileAction::Stage,
                FileAction::Discard,
                FileAction::IgnoreFile,
                FileAction::IgnoreExtension,
                FileAction::Open,
                FileAction::ShowInFolder,
                FileAction::CopyPath,
                FileAction::DiffTool,
            ]
        );
        assert!(items.contains(&MenuItem::Action {
            action: FileAction::IgnoreExtension,
            text: "Ignore all .rs files".to_owned(),
            shortcut: None,
        }));
    }

    #[test]
    fn staged_and_conflicted_menus_fit_their_files() {
        let staged = actions(&menu_items(
            ChangeArea::Staged,
            &file("gone", ChangeStatus::Deleted),
        ));
        assert_eq!(staged[0], FileAction::Unstage);
        assert!(!staged.contains(&FileAction::Open));
        assert!(!staged.contains(&FileAction::IgnoreExtension));
        let untracked = actions(&menu_items(
            ChangeArea::Unstaged,
            &file("notes.txt", ChangeStatus::Untracked),
        ));
        assert!(!untracked.contains(&FileAction::DiffTool));
        let conflicted = actions(&menu_items(
            ChangeArea::Conflicted,
            &file("shared.txt", ChangeStatus::Conflicted),
        ));
        assert_eq!(
            conflicted[..4],
            [
                FileAction::UseOurs,
                FileAction::UseTheirs,
                FileAction::MarkResolved,
                FileAction::MergeTool,
            ]
        );
        assert!(!conflicted.contains(&FileAction::DiffTool));
    }

    #[test]
    fn finds_file_extensions() {
        assert_eq!(extension("src/main.rs"), Some("rs"));
        assert_eq!(extension("archive.tar.gz"), Some("gz"));
        assert_eq!(extension(".gitignore"), None);
        assert_eq!(extension("dir.d/Makefile"), None);
        assert_eq!(extension("trailing."), None);
    }
}
