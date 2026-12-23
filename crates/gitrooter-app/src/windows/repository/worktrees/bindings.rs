use slint::{ComponentHandle, SharedString};

use crate::WorktreesViewState;
use crate::windows::repository::Command;
use crate::windows::repository::handlers::{handler0, handler1};
use crate::windows::repository::worktrees::diff_mode::DiffMode;
use crate::windows::repository::worktrees::rows::SortOrder;
use crate::windows::repository::worktrees::{DEFAULT_PATH_CHARS, LIST_SPLITTER, WorktreesView};
use crate::windows::system_open::{open_folder, open_terminal};

impl WorktreesView {
    pub(super) fn bind(&self) {
        let ui = self.workspace.window.global::<WorktreesViewState>();
        self.bind_list(&ui);
        self.bind_selected(&ui);
        self.bind_diff_choices(&ui);
    }

    fn bind_list(&self, ui: &WorktreesViewState) {
        let this = &self.this;
        ui.on_row_clicked(handler1(this, |view, id: SharedString| view.select(&id)));
        ui.on_moved(handler1(this, |view, rows: i32| view.move_selection(rows)));
        ui.on_filter_edited(handler1(this, |view, text: SharedString| {
            *view.filter.borrow_mut() = text.into();
            view.refresh_rows();
        }));
        ui.on_sort_selected(handler1(this, |view, index: i32| {
            view.sort.set(SortOrder::from_index(index));
            view.refresh_rows();
            view.reveal_selected();
        }));
        ui.on_path_chars_changed(handler1(this, |view, chars: i32| {
            let chars = usize::try_from(chars).unwrap_or(DEFAULT_PATH_CHARS);
            if view.path_chars.replace(chars) != chars {
                view.refresh_rows();
            }
        }));
        ui.on_list_resized(handler1(this, |view, width: f32| {
            view.workspace.save_splitter(LIST_SPLITTER, width);
        }));
        ui.on_locate(handler1(this, |view, id: SharedString| view.locate(&id)));
        ui.on_prune(handler1(this, |view, id: SharedString| view.prune_one(&id)));
        ui.on_prune_stale(handler0(this, |view| view.prune_stale()));
    }

    fn bind_selected(&self, ui: &WorktreesViewState) {
        let this = &self.this;
        ui.on_open_folder(handler0(this, |view| {
            view.open_selected(open_folder, "Could not open the folder");
        }));
        ui.on_open_terminal(handler0(this, |view| {
            view.open_selected(open_terminal, "Could not open a terminal");
        }));
        ui.on_pull_request_shown(handler1(this, |view, number: i32| {
            if let Ok(number) = u64::try_from(number) {
                view.workspace.request(Command::ShowPullRequest(number));
            }
        }));
        ui.on_open_window(handler0(this, |view| view.open_window()));
        ui.on_path_copied(handler0(this, |view| {
            view.workspace.toasts.info("Path copied", "");
        }));
    }

    fn bind_diff_choices(&self, ui: &WorktreesViewState) {
        let this = &self.this;
        ui.on_diff_mode_selected(handler1(this, |view, mode: i32| {
            view.set_mode(DiffMode::from_index(mode));
        }));
        ui.on_base_selected(handler1(this, |view, branch: SharedString| {
            view.set_base(Some(&branch));
        }));
        ui.on_branch_filter_edited(handler1(this, |view, text: SharedString| {
            *view.branch_filter.borrow_mut() = text.into();
            view.refresh_branch_choices();
        }));
    }
}
