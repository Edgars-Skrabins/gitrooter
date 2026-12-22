use std::rc::Rc;
use std::sync::Arc;

use slint::{Model, ModelRc, VecModel};

use crate::DiffViewAction;
use crate::diff_view::{HunkRef, LineSelection};
use crate::windows::repository::changes::file_list::ChangeArea;
use crate::windows::repository::changes::file_menu::conflict_sides;
use crate::windows::repository::changes::patch_action::{
    PatchOperation, PreparedPatch, hunk_selection, operations,
};
use crate::windows::repository::changes::{ChangesView, global, patch_action};
use crate::windows::repository::{Confirmation, RepositoryController};

impl ChangesView {
    pub(super) fn refresh_patch_actions(&self, controller: &Rc<RepositoryController>) {
        let ui = global(controller);
        let state = self.state.borrow();
        let shown = state.shown.as_ref();
        let file = shown.and_then(|shown| shown.diff.files.first());
        let area = shown.map(|shown| shown.selected.area);
        let sides = shown
            .filter(|shown| shown.selected.area == ChangeArea::Conflicted)
            .map(|shown| conflict_sides(controller, &shown.selected.path));
        let notice = match (sides, area, file) {
            (Some(sides), ..) if sides.is_one_sided() => None,
            (Some(sides), ..) if sides.explanation().is_some() => sides.explanation(),
            (_, Some(area), Some(file)) => patch_action::blocked_reason(area, file),
            _ => None,
        };
        let available: &[PatchOperation] = match (area, file, notice) {
            (Some(area), Some(file), None) if !file.hunks.is_empty() => operations(area),
            _ => &[],
        };
        ui.set_patch_notice(notice.unwrap_or_default().into());
        self.diff.set_hunk_actions(actions(
            &available
                .iter()
                .map(|operation| {
                    (
                        operation.id(),
                        operation.hunk_text().to_owned(),
                        operation.is_destructive(),
                    )
                })
                .collect::<Vec<_>>(),
        ));
        let selected = self.diff.selected_line_count();
        let line_actions: Vec<(&str, String, bool)> = if selected > 0 {
            available
                .iter()
                .map(|operation| {
                    (
                        operation.id(),
                        operation.lines_text(selected),
                        operation.is_destructive(),
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        ui.set_line_actions(actions(&line_actions));
    }

    pub(super) fn hunk_action(
        &self,
        controller: &Rc<RepositoryController>,
        operation: PatchOperation,
        hunk: HunkRef,
    ) {
        let selection = {
            let state = self.state.borrow();
            state
                .shown
                .as_ref()
                .and_then(|shown| hunk_selection(shown.diff.files.get(hunk.file)?, hunk))
        };
        if let Some(selection) = selection {
            self.apply_patch(controller, operation, &selection, "this hunk");
        }
    }

    pub(super) fn line_action(
        &self,
        controller: &Rc<RepositoryController>,
        operation: PatchOperation,
    ) {
        if let Some(selection) = self.diff.selection() {
            let what = match selection.len() {
                1 => "the selected line".to_owned(),
                count => format!("the {count} selected lines"),
            };
            self.apply_patch(controller, operation, &selection, &what);
        }
    }

    fn apply_patch(
        &self,
        controller: &Rc<RepositoryController>,
        operation: PatchOperation,
        selection: &LineSelection,
        what: &str,
    ) {
        let prepared = {
            let state = self.state.borrow();
            let Some(shown) = state.shown.as_ref() else {
                return;
            };
            PreparedPatch::new(
                shown.load.clone(),
                Arc::clone(&shown.diff),
                selection.clone(),
                operation,
            )
            .map(|patch| (patch, shown.selected.path.clone()))
        };
        let (patch, path) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                controller.workspace.toasts.error(
                    &format!("Cannot {} {what}", operation.label().to_lowercase()),
                    &format!("{}.", capitalized(&error.to_string())),
                    "",
                );
                return;
            }
        };
        let label = format!("{} {what}", operation.label());
        let run = move |controller: &Rc<RepositoryController>| {
            controller
                .workspace
                .run_index_action(label, move |action| patch.apply(action.repository()));
        };
        if operation.is_destructive() {
            controller.confirm(
                Confirmation {
                    title: "Discard changes?".to_owned(),
                    message: format!(
                        "Discard {what} in {path}? The change is removed from the file on disk and cannot be undone."
                    ),
                    confirm_text: "Discard".to_owned(),
                    danger: true,
                },
                run,
            );
        } else {
            run(controller);
        }
    }
}

pub(super) fn actions(items: &[(&str, String, bool)]) -> ModelRc<DiffViewAction> {
    let actions: Vec<DiffViewAction> = items
        .iter()
        .map(|(id, text, danger)| DiffViewAction {
            id: (*id).into(),
            text: text.as_str().into(),
            danger: *danger,
        })
        .collect();
    ModelRc::from(Rc::new(VecModel::from(actions)) as Rc<dyn Model<Data = DiffViewAction>>)
}

fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}
