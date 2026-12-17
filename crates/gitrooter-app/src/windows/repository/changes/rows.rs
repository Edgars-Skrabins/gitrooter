use slint::{Model, VecModel};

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

pub fn sync_model<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    let shared = model.row_count().min(rows.len());
    for (index, row) in rows.iter().enumerate().take(shared) {
        if model.row_data(index).as_ref() != Some(row) {
            model.set_row_data(index, row.clone());
        }
    }
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
    for row in rows.into_iter().skip(shared) {
        model.push(row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syncs_rows_in_place() {
        let model = VecModel::from(vec![1, 2, 3]);
        sync_model(&model, vec![1, 5, 3, 4]);
        assert_eq!(model.iter().collect::<Vec<_>>(), vec![1, 5, 3, 4]);
        sync_model(&model, vec![1]);
        assert_eq!(model.iter().collect::<Vec<_>>(), vec![1]);
        sync_model(&model, Vec::new());
        assert_eq!(model.row_count(), 0);
    }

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
