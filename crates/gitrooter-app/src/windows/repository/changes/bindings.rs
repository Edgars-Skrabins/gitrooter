use std::rc::Rc;

use slint::{ModelRc, SharedString};

use crate::windows::repository::changes::file_action::{FileAction, toggle_action};
use crate::windows::repository::changes::file_list::ChangeArea;
use crate::windows::repository::changes::patch_action::PatchOperation;
use crate::windows::repository::changes::rows::change_area;
use crate::windows::repository::changes::{
    AREAS, ChangesView, STAGED_TREE, UNSTAGED_TREE, global, tree_choice,
};
use crate::windows::repository::handlers::{handler0, handler1, handler2};
use crate::{ChangesArea, ChangesRow};

const LIST_SPLITTER: &str = "changes.files";

impl ChangesView {
    pub(super) fn setup(&self) {
        let state = global(&self.workspace);
        state.set_conflicted_rows(ModelRc::from(Rc::clone(&self.conflicted_rows)));
        state.set_unstaged_rows(ModelRc::from(Rc::clone(&self.unstaged_rows)));
        state.set_staged_rows(ModelRc::from(Rc::clone(&self.staged_rows)));
        if let Some(width) = self.workspace.splitter(LIST_SPLITTER) {
            state.set_list_width(width);
        }
        self.restore_choices();
        self.restore_message();
        self.conflicts.setup();
        self.show_empty();
        self.refresh_commit();
        self.bind();
    }

    fn restore_choices(&self) {
        let ui = global(&self.workspace);
        let saved = self.workspace.window_state();
        let choice = |key: &str| saved.view_choice(key).unwrap_or_default();
        ui.set_unstaged_tree(choice(UNSTAGED_TREE));
        ui.set_staged_tree(choice(STAGED_TREE));
        let trees = &mut self.state.borrow_mut().trees;
        for area in AREAS {
            if tree_choice(area).is_some_and(choice) {
                trees.insert(area);
            }
        }
    }

    fn bind(&self) {
        let state = global(&self.workspace);
        let weak = self.this.clone();
        state.on_row_clicked(handler2(
            &weak,
            |view, area: ChangesArea, row: ChangesRow| {
                view.row_clicked(change_area(area), &row);
            },
        ));
        state.on_row_activated(handler2(
            &weak,
            |view, area: ChangesArea, row: ChangesRow| {
                if !row.folder {
                    let area = change_area(area);
                    view.select(area, row.key.to_string());
                    view.file_action(toggle_action(area));
                }
            },
        ));
        state.on_row_context_requested(handler2(
            &weak,
            |view, area: ChangesArea, row: ChangesRow| {
                view.context_requested(change_area(area), &row);
            },
        ));
        state.on_menu_activated(handler1(&weak, |view, id: SharedString| {
            view.menu_activated(&id).unwrap_or_default().into()
        }));
        state.on_conflict_action(handler2(
            &weak,
            |view, row: ChangesRow, id: SharedString| {
                view.select(ChangeArea::Conflicted, row.key.to_string());
                if let Some(action) = FileAction::from_id(&id) {
                    view.file_action(action);
                }
            },
        ));
        state.on_tree_toggled(handler2(&weak, |view, area: ChangesArea, tree: bool| {
            view.tree_toggled(change_area(area), tree);
        }));
        state.on_stage_all(handler0(&weak, |view| view.stage_all()));
        state.on_unstage_all(handler0(&weak, |view| {
            view.workspace
                .run_index_action("Unstage all", |action| action.repository().unstage_all());
        }));
        state.on_toggle_selected(handler0(&weak, |view| {
            if let Some(selected) = view.selected() {
                view.file_action(toggle_action(selected.area));
            }
        }));
        state.on_discard_selected(handler0(&weak, |view| {
            if view
                .selected()
                .is_some_and(|selected| selected.area != ChangeArea::Conflicted)
            {
                view.file_action(FileAction::Discard);
            }
        }));
        state.on_move_selection(handler1(&weak, |view, delta: i32| {
            view.move_selection(isize::try_from(delta).unwrap_or_default());
        }));
        state.on_list_resized(handler1(&weak, |view, width: f32| {
            view.workspace.save_splitter(LIST_SPLITTER, width);
        }));
        state.on_file_action(handler1(&weak, |view, id: SharedString| {
            if let Some(action) = FileAction::from_id(&id) {
                view.file_action(action);
            }
        }));
        state.on_line_action(handler1(&weak, |view, id: SharedString| {
            if let Some(operation) = PatchOperation::from_id(&id) {
                view.line_action(operation);
            }
        }));
        state.on_summary_edited(handler1(&weak, |view, _: SharedString| {
            view.refresh_commit();
        }));
        state.on_description_edited(handler0(&weak, |view| {
            view.save_message();
        }));
        state.on_amend_toggled(handler1(&weak, |view, amend: bool| {
            view.amend_toggled(amend);
        }));
        state.on_commit(handler1(&weak, |view, push: bool| {
            view.commit(push);
        }));
    }
}
