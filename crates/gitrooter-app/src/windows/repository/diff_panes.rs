use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::Diff;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::diff_view::{DiffLayout, DiffViewController, HunkRef, LineSelection};
use crate::model_index::{count, index};
use crate::windows::repository::RepositoryController;
use crate::windows::repository::handlers::{handler1, handler2, handler3};
use crate::{
    DiffPaneData, DiffPaneId, DiffPaneScroll, DiffPanes as DiffPanesState, DiffViewAction,
};

const PANES: [DiffPaneId; 7] = [
    DiffPaneId::History,
    DiffPaneId::Changes,
    DiffPaneId::Worktrees,
    DiffPaneId::Stash,
    DiffPaneId::File,
    DiffPaneId::PullRequest,
    DiffPaneId::Branch,
];
const DEFAULT_CONTEXT_LINES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffEvent {
    SelectionChanged,
    OptionsChanged,
    OpenFile(usize),
    ShowHistory(usize),
    HunkAction { id: String, hunk: HunkRef },
}

pub struct DiffPane {
    position: usize,
    diff: Rc<DiffViewController>,
    states: Rc<VecModel<DiffPaneData>>,
    scroll: Cell<(f32, f32)>,
}

impl DiffPane {
    fn state(&self) -> DiffPaneData {
        self.states.row_data(self.position).unwrap_or_default()
    }

    fn update(&self, change: impl FnOnce(&mut DiffPaneData)) {
        let mut state = self.state();
        change(&mut state);
        self.states.set_row_data(self.position, state);
    }

    pub fn show(&self, diff: impl Into<Arc<Diff>>) {
        self.diff.set_diff(diff);
        let summary = self.diff.summary();
        let selected = self.diff.selected_line_count();
        self.update(|state| {
            state.additions = count(summary.additions);
            state.deletions = count(summary.deletions);
            state.max_columns = count(summary.max_columns);
            state.gutter_digits = count(summary.gutter_digits);
            state.selected_lines = count(selected);
            state.loading = false;
        });
    }

    pub fn clear(&self) {
        self.diff.clear();
        self.update(|state| {
            state.additions = 0;
            state.deletions = 0;
            state.selected_lines = 0;
        });
    }

    pub fn set_loading(&self, loading: bool) {
        self.update(|state| state.loading = loading);
    }

    pub fn set_empty(&self, title: &str, message: &str) {
        self.update(|state| {
            state.empty_title = title.into();
            state.empty_message = message.into();
        });
    }

    pub fn set_hunk_actions(&self, actions: ModelRc<DiffViewAction>) {
        self.update(|state| state.hunk_actions = actions);
    }

    pub fn scroll(&self) -> (f32, f32) {
        self.scroll.get()
    }

    pub fn scroll_to(&self, x: f32, y: f32) {
        self.scroll.set((x, y));
        self.update(|state| state.scroll_serial = state.scroll_serial.wrapping_add(1));
    }

    pub fn context_lines(&self) -> usize {
        usize::try_from(self.state().context_lines).unwrap_or(DEFAULT_CONTEXT_LINES)
    }

    pub fn ignore_whitespace(&self) -> bool {
        self.state().ignore_whitespace
    }

    pub fn totals(&self) -> crate::diff_view::DiffSummary {
        self.diff.summary()
    }

    pub fn selection(&self) -> Option<LineSelection> {
        self.diff.selection()
    }

    pub fn selected_line_count(&self) -> usize {
        self.diff.selected_line_count()
    }

    pub fn file_path(&self, file: usize) -> Option<String> {
        self.diff.file_path(file)
    }

    fn set_split(&self, split: bool) {
        self.diff.set_layout(DiffLayout::for_split(split));
        let selected = self.diff.selected_line_count();
        self.update(|state| {
            state.side_by_side = split;
            state.selected_lines = count(selected);
        });
    }

    fn select<T>(&self, change: impl FnOnce(&DiffViewController) -> T) -> T {
        let changed = change(&self.diff);
        let selected = self.diff.selected_line_count();
        self.update(|state| state.selected_lines = count(selected));
        changed
    }
}

pub struct DiffPanes {
    states: Rc<VecModel<DiffPaneData>>,
    panes: [Rc<DiffPane>; PANES.len()],
}

impl DiffPanes {
    pub fn new() -> DiffPanes {
        let diffs = PANES.map(|_| DiffViewController::new());
        let states: Vec<DiffPaneData> = diffs
            .iter()
            .map(|diff| DiffPaneData {
                rows: diff.rows(),
                files: diff.files(),
                gutter_digits: count(DEFAULT_CONTEXT_LINES),
                context_lines: count(DEFAULT_CONTEXT_LINES),
                ..DiffPaneData::default()
            })
            .collect();
        let states = Rc::new(VecModel::from(states));
        let mut position = 0;
        let panes = diffs.map(|diff| {
            let pane = Rc::new(DiffPane {
                position,
                diff,
                states: Rc::clone(&states),
                scroll: Cell::new((0.0, 0.0)),
            });
            position += 1;
            pane
        });
        DiffPanes { states, panes }
    }

    pub fn get(&self, id: DiffPaneId) -> Rc<DiffPane> {
        Rc::clone(self.pane(id))
    }

    fn pane(&self, id: DiffPaneId) -> &Rc<DiffPane> {
        &self.panes[match id {
            DiffPaneId::History => 0,
            DiffPaneId::Changes => 1,
            DiffPaneId::Worktrees => 2,
            DiffPaneId::Stash => 3,
            DiffPaneId::File => 4,
            DiffPaneId::PullRequest => 5,
            DiffPaneId::Branch => 6,
        }]
    }
}

fn choice_name(id: DiffPaneId, choice: &str) -> String {
    let pane = match id {
        DiffPaneId::History => "history",
        DiffPaneId::Changes => "changes",
        DiffPaneId::Worktrees => "worktrees",
        DiffPaneId::Stash => "stash",
        DiffPaneId::File => "file",
        DiffPaneId::PullRequest => "pull-request",
        DiffPaneId::Branch => "branch",
    };
    format!("{pane}-{choice}")
}

const SPLIT: &str = "split";
const WRAP: &str = "wrap";

impl RepositoryController {
    pub(super) fn start_diff_panes(self: &Rc<Self>) {
        let saved = self.workspace.window_state();
        for id in PANES {
            let choice = |name: &str| {
                saved
                    .view_choice(&choice_name(id, name))
                    .unwrap_or_default()
            };
            let pane = self.diff_panes.pane(id);
            pane.set_split(choice(SPLIT));
            pane.update(|state| state.wrap = choice(WRAP));
        }
        self.show_diff_settings();
        self.bind_diff_panes();
    }

    pub(super) fn show_diff_settings(&self) {
        let settings = self.workspace.settings();
        for id in PANES {
            self.diff_panes.pane(id).update(|state| {
                state.context_lines = i32::try_from(settings.default_diff_context)
                    .unwrap_or(count(DEFAULT_CONTEXT_LINES));
                state.ignore_whitespace = settings.diff_ignore_whitespace;
            });
        }
    }

    fn bind_diff_panes(self: &Rc<Self>) {
        let ui = self.workspace.window.global::<DiffPanesState>();
        ui.set_panes(ModelRc::from(Rc::clone(&self.diff_panes.states)));
        self.bind_diff_view(&ui);
        self.bind_diff_options(&ui);
        self.bind_diff_actions(&ui);
        self.bind_diff_selection(&ui);
    }

    fn bind_diff_view(self: &Rc<Self>, ui: &DiffPanesState) {
        let this = &Rc::downgrade(self);
        ui.on_scroll_position(handler1(this, |controller, id: DiffPaneId| {
            let (x, y) = controller.diff_panes.pane(id).scroll();
            DiffPaneScroll { x, y }
        }));
        ui.on_scrolled(handler3(
            this,
            |controller, id: DiffPaneId, x: f32, y: f32| {
                controller.diff_panes.pane(id).scroll.set((x, y));
            },
        ));
        ui.on_next_change(handler3(
            this,
            |controller, id: DiffPaneId, row: i32, direction: i32| {
                let diff = &controller.diff_panes.pane(id).diff;
                diff.next_change(index(row), direction > 0)
                    .map_or(-1, count)
            },
        ));
        ui.on_rows_shown(handler3(
            this,
            |controller, id: DiffPaneId, first: i32, visible: i32| {
                let first = index(first);
                let pane = controller.diff_panes.pane(id);
                pane.diff.show_rows(first..first + index(visible));
            },
        ));
        ui.on_copy_selection(handler1(this, |controller, id: DiffPaneId| {
            controller.diff_panes.pane(id).diff.selected_text().into()
        }));
    }

    fn bind_diff_options(self: &Rc<Self>, ui: &DiffPanesState) {
        let this = &Rc::downgrade(self);
        ui.on_layout_toggled(handler2(this, |controller, id: DiffPaneId, split: bool| {
            controller.diff_panes.pane(id).set_split(split);
            controller
                .workspace
                .save_view_choice(&choice_name(id, SPLIT), split);
            controller.diff_event(id, DiffEvent::SelectionChanged);
        }));
        ui.on_wrap_toggled(handler2(this, |controller, id: DiffPaneId, wrap: bool| {
            let pane = controller.diff_panes.pane(id);
            pane.update(|state| state.wrap = wrap);
            controller
                .workspace
                .save_view_choice(&choice_name(id, WRAP), wrap);
        }));
        ui.on_context_lines_changed(handler2(this, |controller, id: DiffPaneId, lines: i32| {
            let pane = controller.diff_panes.pane(id);
            pane.update(|state| state.context_lines = lines);
            controller.diff_event(id, DiffEvent::OptionsChanged);
        }));
        ui.on_ignore_whitespace_changed(handler2(
            this,
            |controller, id: DiffPaneId, ignore: bool| {
                let pane = controller.diff_panes.pane(id);
                pane.update(|state| state.ignore_whitespace = ignore);
                controller.diff_event(id, DiffEvent::OptionsChanged);
            },
        ));
    }

    fn bind_diff_actions(self: &Rc<Self>, ui: &DiffPanesState) {
        let this = &Rc::downgrade(self);
        ui.on_open_file(handler2(this, |controller, id: DiffPaneId, file: i32| {
            controller.diff_event(id, DiffEvent::OpenFile(index(file)));
        }));
        ui.on_show_history(handler2(this, |controller, id: DiffPaneId, file: i32| {
            controller.diff_event(id, DiffEvent::ShowHistory(index(file)));
        }));
        let weak = Rc::downgrade(self);
        ui.on_hunk_action(move |id, action, file, hunk| {
            if let Some(controller) = weak.upgrade() {
                let event = DiffEvent::HunkAction {
                    id: action.into(),
                    hunk: HunkRef {
                        file: index(file),
                        hunk: index(hunk),
                    },
                };
                controller.diff_event(id, event);
            }
        });
    }

    fn bind_diff_selection(self: &Rc<Self>, ui: &DiffPanesState) {
        let weak = Rc::downgrade(self);
        let select = move |id: DiffPaneId, change: &dyn Fn(&DiffViewController)| {
            if let Some(controller) = weak.upgrade() {
                controller.diff_panes.pane(id).select(change);
                controller.diff_event(id, DiffEvent::SelectionChanged);
            }
        };
        let changed = select.clone();
        ui.on_file_toggled(move |id, file| changed(id, &|diff| diff.toggle_file(index(file))));
        let changed = select.clone();
        ui.on_all_files_toggled(move |id, collapsed| {
            changed(id, &|diff| diff.set_all_collapsed(collapsed));
        });
        let changed = select.clone();
        ui.on_gutter_pressed(move |id, row, side, extend| {
            changed(id, &|diff| diff.press(index(row), side, extend));
        });
        let weak = Rc::downgrade(self);
        ui.on_line_stepped(move |id, row, delta, extend| {
            let delta = isize::try_from(delta).unwrap_or_default();
            let next = weak.upgrade().and_then(|controller| {
                let pane = controller.diff_panes.pane(id);
                let next = pane.select(|diff| diff.step(index(row), delta, extend));
                controller.diff_event(id, DiffEvent::SelectionChanged);
                next
            });
            next.map_or(-1, count)
        });
        let changed = select.clone();
        ui.on_gutter_dragged(move |id, row, side| {
            changed(id, &|diff| diff.drag(index(row), side));
        });
        ui.on_selection_cleared(move |id| select(id, &DiffViewController::clear_selection));
    }

    fn diff_event(&self, id: DiffPaneId, event: DiffEvent) {
        self.view_of(id).on_diff(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panes_are_independent() {
        let panes = DiffPanes::new();
        panes.get(DiffPaneId::Changes).set_loading(true);
        panes.get(DiffPaneId::Stash).scroll_to(3.0, -40.0);
        assert!(panes.get(DiffPaneId::Changes).state().loading);
        assert!(!panes.get(DiffPaneId::History).state().loading);
        assert_eq!(panes.get(DiffPaneId::Stash).scroll(), (3.0, -40.0));
        assert_eq!(panes.get(DiffPaneId::Worktrees).scroll(), (0.0, 0.0));
    }
}
