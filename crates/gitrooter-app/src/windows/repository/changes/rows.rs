use crate::windows::repository::changes::file_list::{ChangeArea, ChangeStatus, ListEntry};
use crate::{ChangesArea, ChangesFileStatus, ChangesRow};

pub fn view_row(entry: &ListEntry) -> ChangesRow {
    ChangesRow {
        key: entry.key.clone().into(),
        folder: entry.folder,
        name: entry.name.clone().into(),
        detail: entry.detail.clone().into(),
        depth: i32::try_from(entry.depth).unwrap_or(i32::MAX),
        expanded: entry.expanded,
        status: view_status(entry.status),
    }
}

pub fn view_status(status: ChangeStatus) -> ChangesFileStatus {
    match status {
        ChangeStatus::Added => ChangesFileStatus::Added,
        ChangeStatus::Modified => ChangesFileStatus::Modified,
        ChangeStatus::Deleted => ChangesFileStatus::Deleted,
        ChangeStatus::Renamed => ChangesFileStatus::Renamed,
        ChangeStatus::Untracked => ChangesFileStatus::Untracked,
        ChangeStatus::Conflicted => ChangesFileStatus::Conflicted,
    }
}

pub fn view_area(area: ChangeArea) -> ChangesArea {
    match area {
        ChangeArea::Conflicted => ChangesArea::Conflicted,
        ChangeArea::Unstaged => ChangesArea::Unstaged,
        ChangeArea::Staged => ChangesArea::Staged,
    }
}

pub fn change_area(area: ChangesArea) -> ChangeArea {
    match area {
        ChangesArea::Conflicted => ChangeArea::Conflicted,
        ChangesArea::Unstaged => ChangeArea::Unstaged,
        ChangesArea::Staged => ChangeArea::Staged,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_areas_both_ways() {
        for area in [
            ChangeArea::Conflicted,
            ChangeArea::Unstaged,
            ChangeArea::Staged,
        ] {
            assert_eq!(change_area(view_area(area)), area);
        }
        assert_eq!(
            view_status(ChangeStatus::Untracked),
            ChangesFileStatus::Untracked
        );
    }
}
