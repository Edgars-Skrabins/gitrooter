use std::rc::{Rc, Weak};

use slint::{ModelRc, SharedString};

use crate::windows::repository::RepositoryController;
use crate::windows::repository::changes::file_action::{FileAction, toggle_action};
use crate::windows::repository::changes::file_list::ChangeArea;
use crate::windows::repository::changes::patch_action::PatchOperation;
use crate::windows::repository::changes::rows::change_area;
use crate::windows::repository::changes::{
    AREAS, ChangesView, STAGED_TREE, UNSTAGED_TREE, global, tree_choice,
};
use crate::{ChangesArea, ChangesRow};

const LIST_SPLITTER: &str = "changes.files";

impl ChangesView {
    pub(super) fn setup(&self, controller: &Rc<RepositoryController>) {
        let state = global(controller);
        state.set_conflicted_rows(ModelRc::from(Rc::clone(&self.conflicted_rows)));
        state.set_unstaged_rows(ModelRc::from(Rc::clone(&self.unstaged_rows)));
        state.set_staged_rows(ModelRc::from(Rc::clone(&self.staged_rows)));
        if let Some(width) = controller
            .workspace
            .window_state()
            .splitter_positions
            .get(LIST_SPLITTER)
        {
            state.set_list_width(*width);
        }
        self.restore_choices(controller);
        self.restore_message(controller);
        self.conflicts.setup(controller);
        self.show_empty(controller);
        self.refresh_commit(controller);
        self.bind(controller);
    }

    fn restore_choices(&self, controller: &Rc<RepositoryController>) {
        let ui = global(controller);
        let saved = controller.workspace.window_state();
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

    fn bind(&self, controller: &Rc<RepositoryController>) {
        let state = global(controller);
        let weak = Rc::downgrade(controller);
        state.on_row_clicked(handler2(
            &weak,
            |view, controller, area: ChangesArea, row: ChangesRow| {
                view.row_clicked(controller, change_area(area), &row);
            },
        ));
        state.on_row_activated(handler2(
            &weak,
            |view, controller, area: ChangesArea, row: ChangesRow| {
                if !row.folder {
                    let area = change_area(area);
                    view.select(controller, area, row.key.to_string());
                    view.file_action(controller, toggle_action(area));
                }
            },
        ));
        state.on_row_context_requested(handler2(
            &weak,
            |view, controller, area: ChangesArea, row: ChangesRow| {
                view.context_requested(controller, change_area(area), &row);
            },
        ));
        let menu = weak.clone();
        state.on_menu_activated(move |id| {
            menu.upgrade()
                .and_then(|controller| controller.changes.menu_activated(&controller, &id))
                .unwrap_or_default()
                .into()
        });
        state.on_conflict_action(handler2(
            &weak,
            |view, controller, row: ChangesRow, id: SharedString| {
                view.select(controller, ChangeArea::Conflicted, row.key.to_string());
                if let Some(action) = FileAction::from_id(&id) {
                    view.file_action(controller, action);
                }
            },
        ));
        state.on_tree_toggled(handler2(
            &weak,
            |view, controller, area: ChangesArea, tree: bool| {
                view.tree_toggled(controller, change_area(area), tree);
            },
        ));
        state.on_stage_all(handler0(&weak, |view, controller| {
            view.stage_all(controller)
        }));
        state.on_unstage_all(handler0(&weak, |_, controller| {
            controller
                .workspace
                .run_index_action("Unstage all", |action| action.repository().unstage_all());
        }));
        state.on_toggle_selected(handler0(&weak, |view, controller| {
            if let Some(selected) = view.selected() {
                view.file_action(controller, toggle_action(selected.area));
            }
        }));
        state.on_discard_selected(handler0(&weak, |view, controller| {
            if view
                .selected()
                .is_some_and(|selected| selected.area != ChangeArea::Conflicted)
            {
                view.file_action(controller, FileAction::Discard);
            }
        }));
        state.on_move_selection(handler1(&weak, |view, controller, delta: i32| {
            view.move_selection(controller, isize::try_from(delta).unwrap_or_default());
        }));
        state.on_list_resized(handler1(&weak, |_, controller, width: f32| {
            controller.workspace.update_window_state(|state| {
                state
                    .splitter_positions
                    .insert(LIST_SPLITTER.to_owned(), width);
            });
        }));
        state.on_file_action(handler1(&weak, |view, controller, id: SharedString| {
            if let Some(action) = FileAction::from_id(&id) {
                view.file_action(controller, action);
            }
        }));
        state.on_line_action(handler1(&weak, |view, controller, id: SharedString| {
            if let Some(operation) = PatchOperation::from_id(&id) {
                view.line_action(controller, operation);
            }
        }));
        state.on_summary_edited(handler1(&weak, |view, controller, _: SharedString| {
            view.refresh_commit(controller);
        }));
        state.on_description_edited(handler0(&weak, |view, controller| {
            view.save_message(controller);
        }));
        state.on_amend_toggled(handler1(&weak, |view, controller, amend: bool| {
            view.amend_toggled(controller, amend);
        }));
        state.on_commit(handler1(&weak, |view, controller, push: bool| {
            view.commit(controller, push);
        }));
    }
}

fn handler0(
    weak: &Weak<RepositoryController>,
    action: impl Fn(&ChangesView, &Rc<RepositoryController>) + 'static,
) -> impl FnMut() + 'static {
    let weak = weak.clone();
    move || {
        if let Some(controller) = weak.upgrade() {
            action(&controller.changes, &controller);
        }
    }
}

fn handler1<A>(
    weak: &Weak<RepositoryController>,
    action: impl Fn(&ChangesView, &Rc<RepositoryController>, A) + 'static,
) -> impl FnMut(A) + 'static {
    let weak = weak.clone();
    move |first| {
        if let Some(controller) = weak.upgrade() {
            action(&controller.changes, &controller, first);
        }
    }
}

fn handler2<A, B>(
    weak: &Weak<RepositoryController>,
    action: impl Fn(&ChangesView, &Rc<RepositoryController>, A, B) + 'static,
) -> impl FnMut(A, B) + 'static {
    let weak = weak.clone();
    move |first, second| {
        if let Some(controller) = weak.upgrade() {
            action(&controller.changes, &controller, first, second);
        }
    }
}
