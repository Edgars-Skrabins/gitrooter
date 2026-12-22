use std::collections::{BTreeMap, HashSet};

use gitrooter_git::{FileState, FileStatus, WorkingStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangeArea {
    Conflicted,
    Unstaged,
    Staged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangeStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConflictSides {
    pub ours: bool,
    pub theirs: bool,
}

impl ConflictSides {
    pub fn of(file: &FileStatus) -> ConflictSides {
        let (ours, theirs) = match (file.index, file.work_tree) {
            (FileState::Deleted, FileState::Deleted) => (false, false),
            (FileState::Deleted, _) | (FileState::Unmerged, FileState::Added) => (false, true),
            (_, FileState::Deleted) | (FileState::Added, FileState::Unmerged) => (true, false),
            _ => (true, true),
        };
        ConflictSides { ours, theirs }
    }

    pub fn is_one_sided(self) -> bool {
        self.ours != self.theirs
    }

    pub fn explanation(self) -> Option<&'static str> {
        (!self.ours && !self.theirs)
            .then_some("Neither side has this file. “Mark resolved” removes it.")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub original_path: Option<String>,
    pub status: ChangeStatus,
}

impl FileChange {
    pub fn name(&self) -> &str {
        split_path(&self.path).1
    }

    pub fn directory(&self) -> &str {
        split_path(&self.path).0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChangeLists {
    pub conflicted: Vec<FileChange>,
    pub unstaged: Vec<FileChange>,
    pub staged: Vec<FileChange>,
}

impl ChangeLists {
    pub fn from_status(status: &WorkingStatus) -> ChangeLists {
        let mut lists = ChangeLists::default();
        for file in &status.files {
            if file.is_conflicted {
                lists
                    .conflicted
                    .push(change(file, ChangeStatus::Conflicted));
                continue;
            }
            if let Some(status) = staged_status(file.index) {
                lists.staged.push(change(file, status));
            }
            if let Some(status) = unstaged_status(file.work_tree) {
                lists.unstaged.push(FileChange {
                    original_path: None,
                    ..change(file, status)
                });
            }
        }
        for list in [
            &mut lists.conflicted,
            &mut lists.unstaged,
            &mut lists.staged,
        ] {
            list.sort_by(|left, right| left.path.cmp(&right.path));
        }
        lists
    }

    pub fn list(&self, area: ChangeArea) -> &[FileChange] {
        match area {
            ChangeArea::Conflicted => &self.conflicted,
            ChangeArea::Unstaged => &self.unstaged,
            ChangeArea::Staged => &self.staged,
        }
    }

    pub fn find(&self, area: ChangeArea, path: &str) -> Option<&FileChange> {
        self.list(area).iter().find(|file| file.path == path)
    }

    pub fn total(&self) -> usize {
        self.conflicted.len() + self.unstaged.len() + self.staged.len()
    }
}

fn change(file: &FileStatus, status: ChangeStatus) -> FileChange {
    FileChange {
        path: file.path.clone(),
        original_path: file.original_path.clone(),
        status,
    }
}

fn staged_status(state: FileState) -> Option<ChangeStatus> {
    match state {
        FileState::Unmodified | FileState::Untracked | FileState::Ignored => None,
        other => Some(change_status(other)),
    }
}

fn unstaged_status(state: FileState) -> Option<ChangeStatus> {
    match state {
        FileState::Unmodified | FileState::Ignored => None,
        other => Some(change_status(other)),
    }
}

fn change_status(state: FileState) -> ChangeStatus {
    match state {
        FileState::Added => ChangeStatus::Added,
        FileState::Deleted => ChangeStatus::Deleted,
        FileState::Renamed | FileState::Copied => ChangeStatus::Renamed,
        FileState::Untracked => ChangeStatus::Untracked,
        FileState::Unmerged => ChangeStatus::Conflicted,
        FileState::Modified
        | FileState::TypeChanged
        | FileState::Unmodified
        | FileState::Ignored => ChangeStatus::Modified,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListEntry {
    pub key: String,
    pub folder: bool,
    pub name: String,
    pub detail: String,
    pub depth: usize,
    pub expanded: bool,
    pub status: ChangeStatus,
}

pub fn flat_entries(files: &[FileChange]) -> Vec<ListEntry> {
    files
        .iter()
        .map(|file| file_entry(file, 0, detail(file.directory(), file)))
        .collect()
}

#[derive(Default)]
struct Folder<'a> {
    folders: BTreeMap<&'a str, Folder<'a>>,
    files: Vec<&'a FileChange>,
}

pub fn tree_entries(files: &[FileChange], collapsed: &HashSet<String>) -> Vec<ListEntry> {
    let mut root = Folder::default();
    for file in files {
        let mut folder = &mut root;
        let directory = file.directory();
        if !directory.is_empty() {
            for part in directory.split('/') {
                folder = folder.folders.entry(part).or_default();
            }
        }
        folder.files.push(file);
    }
    let mut entries = Vec::new();
    push_folder(&root, "", 0, collapsed, &mut entries);
    entries
}

fn push_folder(
    folder: &Folder<'_>,
    prefix: &str,
    depth: usize,
    collapsed: &HashSet<String>,
    entries: &mut Vec<ListEntry>,
) {
    for (name, child) in &folder.folders {
        let key = format!("{prefix}{name}/");
        let expanded = !collapsed.contains(&key);
        entries.push(ListEntry {
            key: key.clone(),
            folder: true,
            name: (*name).to_owned(),
            detail: String::new(),
            depth,
            expanded,
            status: ChangeStatus::Modified,
        });
        if expanded {
            push_folder(child, &key, depth + 1, collapsed, entries);
        }
    }
    for file in &folder.files {
        entries.push(file_entry(file, depth, detail("", file)));
    }
}

fn file_entry(file: &FileChange, depth: usize, detail: String) -> ListEntry {
    ListEntry {
        key: file.path.clone(),
        folder: false,
        name: file.name().to_owned(),
        detail,
        depth,
        expanded: false,
        status: file.status,
    }
}

fn detail(directory: &str, file: &FileChange) -> String {
    match &file.original_path {
        Some(original) if directory.is_empty() => format!("from {original}"),
        Some(original) => format!("{directory} · from {original}"),
        None => directory.to_owned(),
    }
}

pub fn split_path(path: &str) -> (&str, &str) {
    match path.rsplit_once('/') {
        Some((directory, name)) => (directory, name),
        None => ("", path),
    }
}

pub fn neighbour<'a>(entries: &'a [ListEntry], key: &str, delta: isize) -> Option<&'a ListEntry> {
    let next = match entries.iter().position(|entry| entry.key == key) {
        Some(index) => index.checked_add_signed(delta)?,
        None if delta < 0 => entries.len().checked_sub(1)?,
        None => 0,
    };
    entries.get(next)
}

pub fn parent_folder<'a>(entries: &'a [ListEntry], key: &str) -> Option<&'a ListEntry> {
    entries
        .iter()
        .rfind(|entry| entry.folder && entry.key != key && key.starts_with(&entry.key))
}

pub fn replacement(previous: &[FileChange], current: &[FileChange], path: &str) -> Option<String> {
    if current.iter().any(|file| file.path == path) {
        return Some(path.to_owned());
    }
    let index = previous.iter().position(|file| file.path == path)?;
    let remaining: Vec<&FileChange> = current.iter().filter(|file| file.path != path).collect();
    let next = index.min(remaining.len().checked_sub(1)?);
    Some(remaining[next].path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, index: FileState, work_tree: FileState) -> FileStatus {
        FileStatus {
            path: path.to_owned(),
            original_path: None,
            index,
            work_tree,
            is_conflicted: false,
        }
    }

    fn changed(path: &str, status: ChangeStatus) -> FileChange {
        FileChange {
            path: path.to_owned(),
            original_path: None,
            status,
        }
    }

    #[test]
    fn conflicts_know_which_sides_have_the_file() {
        let sides = |index, work_tree| {
            let sides = ConflictSides::of(&file("a", index, work_tree));
            (sides.ours, sides.theirs)
        };
        use FileState::{Added, Deleted, Unmerged};
        assert_eq!(sides(Unmerged, Unmerged), (true, true));
        assert_eq!(sides(Added, Added), (true, true));
        assert_eq!(sides(Unmerged, Deleted), (true, false));
        assert_eq!(sides(Added, Unmerged), (true, false));
        assert_eq!(sides(Deleted, Unmerged), (false, true));
        assert_eq!(sides(Unmerged, Added), (false, true));
        assert_eq!(sides(Deleted, Deleted), (false, false));
    }

    #[test]
    fn splits_status_into_conflicted_unstaged_and_staged_lists() {
        let mut renamed = file("src/new.rs", FileState::Renamed, FileState::Unmodified);
        renamed.original_path = Some("src/old.rs".to_owned());
        let mut conflict = file("shared.txt", FileState::Unmerged, FileState::Unmerged);
        conflict.is_conflicted = true;
        let status = WorkingStatus {
            files: vec![
                file("b.txt", FileState::Modified, FileState::Modified),
                file("a.txt", FileState::Unmodified, FileState::Deleted),
                file("notes.txt", FileState::Untracked, FileState::Untracked),
                file("added.txt", FileState::Added, FileState::Unmodified),
                file("type.txt", FileState::TypeChanged, FileState::Unmodified),
                file("hidden.txt", FileState::Ignored, FileState::Ignored),
                renamed,
                conflict,
            ],
            ..WorkingStatus::default()
        };
        let lists = ChangeLists::from_status(&status);
        assert_eq!(
            lists.conflicted,
            vec![changed("shared.txt", ChangeStatus::Conflicted)]
        );
        assert_eq!(
            lists.unstaged,
            vec![
                changed("a.txt", ChangeStatus::Deleted),
                changed("b.txt", ChangeStatus::Modified),
                changed("notes.txt", ChangeStatus::Untracked),
            ]
        );
        assert_eq!(
            lists
                .staged
                .iter()
                .map(|file| (file.path.as_str(), file.status))
                .collect::<Vec<_>>(),
            vec![
                ("added.txt", ChangeStatus::Added),
                ("b.txt", ChangeStatus::Modified),
                ("src/new.rs", ChangeStatus::Renamed),
                ("type.txt", ChangeStatus::Modified),
            ]
        );
        assert_eq!(lists.staged[2].original_path.as_deref(), Some("src/old.rs"));
        assert_eq!(lists.total(), 8);
        assert!(lists.find(ChangeArea::Unstaged, "b.txt").is_some());
        assert!(lists.find(ChangeArea::Staged, "notes.txt").is_none());
    }

    #[test]
    fn flat_entries_show_the_folder_beside_the_name() {
        let mut renamed = changed("src/new.rs", ChangeStatus::Renamed);
        renamed.original_path = Some("old.rs".to_owned());
        let entries = flat_entries(&[changed("README.md", ChangeStatus::Modified), renamed]);
        assert_eq!(entries[0].name, "README.md");
        assert_eq!(entries[0].detail, "");
        assert_eq!(entries[1].name, "new.rs");
        assert_eq!(entries[1].detail, "src · from old.rs");
        assert!(
            entries
                .iter()
                .all(|entry| !entry.folder && entry.depth == 0)
        );
    }

    #[test]
    fn tree_entries_nest_files_under_collapsible_folders() {
        let files = [
            changed("README.md", ChangeStatus::Modified),
            changed("src/app/main.rs", ChangeStatus::Added),
            changed("src/lib.rs", ChangeStatus::Modified),
            changed("tests/a.rs", ChangeStatus::Deleted),
        ];
        let entries = tree_entries(&files, &HashSet::new());
        let shape: Vec<(usize, bool, &str)> = entries
            .iter()
            .map(|entry| (entry.depth, entry.folder, entry.name.as_str()))
            .collect();
        assert_eq!(
            shape,
            vec![
                (0, true, "src"),
                (1, true, "app"),
                (2, false, "main.rs"),
                (1, false, "lib.rs"),
                (0, true, "tests"),
                (1, false, "a.rs"),
                (0, false, "README.md"),
            ]
        );
        assert_eq!(entries[1].key, "src/app/");
        assert_eq!(entries[2].key, "src/app/main.rs");
        assert_eq!(entries[2].detail, "");
        let collapsed = HashSet::from(["src/".to_owned()]);
        let entries = tree_entries(&files, &collapsed);
        assert_eq!(entries.len(), 4);
        assert!(!entries[0].expanded);
        assert_eq!(entries[1].key, "tests/");
    }

    #[test]
    fn moves_between_files_and_folders() {
        let files = [
            changed("a/one.txt", ChangeStatus::Modified),
            changed("a/two.txt", ChangeStatus::Modified),
            changed("three.txt", ChangeStatus::Modified),
        ];
        let entries = tree_entries(&files, &HashSet::new());
        let next = |key: &str, delta| neighbour(&entries, key, delta).map(|entry| &*entry.key);
        assert_eq!(next("a/", 1), Some("a/one.txt"));
        assert_eq!(next("a/one.txt", 1), Some("a/two.txt"));
        assert_eq!(next("a/two.txt", 1), Some("three.txt"));
        assert_eq!(next("three.txt", 1), None);
        assert_eq!(next("a/one.txt", -1), Some("a/"));
        assert_eq!(next("a/", -1), None);
        assert_eq!(next("missing", 1), Some("a/"));
        assert_eq!(next("missing", -1), Some("three.txt"));
        assert_eq!(neighbour(&[], "missing", 1), None);
    }

    #[test]
    fn finds_the_closest_visible_folder() {
        let files = [changed("src/app/main.rs", ChangeStatus::Modified)];
        let entries = tree_entries(&files, &HashSet::new());
        let parent = |entries, key| parent_folder(entries, key).map(|entry| entry.key.clone());
        assert_eq!(parent(&entries, "src/app/main.rs").unwrap(), "src/app/");
        assert_eq!(parent(&entries, "src/app/").unwrap(), "src/");
        assert_eq!(parent(&entries, "src/"), None);
        let closed = tree_entries(&files, &HashSet::from(["src/".to_owned()]));
        assert_eq!(parent(&closed, "src/app/main.rs").unwrap(), "src/");
    }

    #[test]
    fn keeps_the_selection_or_moves_to_the_file_in_its_place() {
        let before = [
            changed("a.txt", ChangeStatus::Modified),
            changed("b.txt", ChangeStatus::Modified),
            changed("c.txt", ChangeStatus::Modified),
        ];
        assert_eq!(
            replacement(&before, &before, "b.txt").as_deref(),
            Some("b.txt")
        );
        let after = [before[0].clone(), before[2].clone()];
        assert_eq!(
            replacement(&before, &after, "b.txt").as_deref(),
            Some("c.txt")
        );
        let after = [before[0].clone()];
        assert_eq!(
            replacement(&before, &after, "c.txt").as_deref(),
            Some("a.txt")
        );
        assert_eq!(replacement(&before, &[], "a.txt"), None);
        assert_eq!(replacement(&[], &after, "x.txt"), None);
    }
}
