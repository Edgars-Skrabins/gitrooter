use std::time::Duration;

use gitrooter_git::CommitId;
use slint::{ModelRc, VecModel};

use crate::model_index::count;
use crate::windows::repository::history::HistoryView;
use crate::windows::repository::history::query::{
    Scope, matching_scopes, scope_index, scope_named,
};

const SEARCH_DELAY: Duration = Duration::from_millis(250);

impl HistoryView {
    pub fn show_commit(&self, id: CommitId) {
        if let Some(index) = self.rows.index_of(&id) {
            self.state.borrow_mut().pending = None;
            self.select_commit(index);
            return;
        }
        let (filtered, waiting) = {
            let mut state = self.state.borrow_mut();
            state.pending = Some(id);
            let filtered = state.filter.is_searching() || state.filter.scope != Scope::All;
            if filtered {
                state.filter.search.clear();
                state.filter.scope = Scope::All;
            }
            (filtered, state.loading || !state.pages.any_started())
        };
        if filtered {
            let ui = self.ui();
            ui.set_search("".into());
            ui.set_scope_index(0);
            self.restart();
        } else if !waiting {
            self.find_pending();
        }
    }

    pub(super) fn parent_clicked(&self, id: &str) {
        let Ok(id) = id.parse::<CommitId>() else {
            return;
        };
        if let Some(index) = self.rows.index_of(&id) {
            self.select_commit(index);
            return;
        }
        self.state.borrow_mut().pending = Some(id);
        self.load_next_page();
    }

    pub(super) fn find_pending(&self) {
        let Some(id) = self.state.borrow().pending.clone() else {
            return;
        };
        if let Some(index) = self.rows.index_of(&id) {
            self.state.borrow_mut().pending = None;
            self.select_commit(index);
        } else if self.state.borrow().has_more {
            self.load_next_page();
        } else {
            self.state.borrow_mut().pending = None;
            self.workspace.toasts.info(
                "Commit not shown",
                &format!(
                    "{} is not part of the history shown with these filters.",
                    id.short()
                ),
            );
        }
    }

    pub(super) fn scope_selected(&self, name: &str) {
        let index = {
            let mut state = self.state.borrow_mut();
            state.filter.scope = scope_named(name);
            state.pending = None;
            scope_index(&state.filter.scope, &state.branch_names)
        };
        self.ui().set_scope_index(count(index.unwrap_or_default()));
        self.restart();
    }

    pub(super) fn show_scope_matches(&self) {
        let ui = self.ui();
        let items: Vec<slint::SharedString> =
            matching_scopes(&self.state.borrow().branch_names, &ui.get_scope_filter())
                .into_iter()
                .map(Into::into)
                .collect();
        ui.set_scope_matches(ModelRc::new(VecModel::from(items)));
    }

    pub(super) fn search_edited(&self) {
        self.state.borrow_mut().pending = None;
        let weak = self.this.clone();
        self.search_timer
            .start(slint::TimerMode::SingleShot, SEARCH_DELAY, move || {
                let Some(view) = weak.upgrade() else {
                    return;
                };
                let search = view.ui().get_search().to_string();
                if view.state.borrow().filter.search == search {
                    return;
                }
                view.state.borrow_mut().filter.search = search;
                view.restart();
            });
    }

    pub(super) fn remotes_toggled(&self, show: bool) {
        {
            let mut state = self.state.borrow_mut();
            state.filter.show_remotes = show;
            state.pending = None;
        }
        self.rows.set_show_remotes(show);
        self.restart();
    }
}
