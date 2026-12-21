use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gitrooter_git::{GraphRow, Head, LogPage};

use crate::windows::repository::RepositoryController;
use crate::windows::repository::history::anchor::{anchor_shift, first_visible, shifted_scroll};
use crate::windows::repository::history::query::RefSource;
use crate::windows::repository::history::{HistoryView, SPLITTER_PREFIX, state_of, with_view};

const PAGE_SIZE: usize = 500;
const PAGE_GROWTH: usize = 4;
const PREFETCH_ROWS: usize = 200;
const MIN_LANES: usize = 6;
const MAX_LANES: usize = 12;

impl HistoryView {
    fn fit_graph(&self, controller: &Rc<RepositoryController>) {
        let resized = controller
            .window_state()
            .splitter_positions
            .contains_key(&format!("{SPLITTER_PREFIX}graph"));
        if resized {
            return;
        }
        let lanes = self.rows.lane_count().clamp(MIN_LANES, MAX_LANES);
        let ui = state_of(controller);
        ui.set_graph_width(lanes as f32 * ui.get_lane_width());
    }

    pub(super) fn reload(&self, controller: &Rc<RepositoryController>) {
        let keep = self.rows.commit_count();
        self.load_first_page(controller, keep);
    }

    pub(super) fn restart(&self, controller: &Rc<RepositoryController>) {
        state_of(controller).set_scroll_y(0.0);
        self.update_uncommitted(controller);
        self.load_first_page(controller, 0);
    }

    fn replace_rows(&self, controller: &Rc<RepositoryController>, commits: Vec<GraphRow>) {
        let first = self.first_visible_commit(controller);
        let before = self.rows.ids();
        self.rows.replace(commits);
        if let Some(shift) = anchor_shift(&before, &self.rows.ids(), first) {
            self.shift_scroll(controller, shift);
        }
    }

    fn first_visible_commit(&self, controller: &Rc<RepositoryController>) -> usize {
        let ui = state_of(controller);
        first_visible(ui.get_scroll_y(), ui.get_row_height()).saturating_sub(self.rows.offset())
    }

    pub(super) fn shift_scroll(&self, controller: &Rc<RepositoryController>, rows: isize) {
        let ui = state_of(controller);
        let scroll = ui.get_scroll_y();
        let shifted = shifted_scroll(scroll, ui.get_row_height(), rows);
        if shifted != scroll {
            ui.set_scroll_y(shifted);
        }
    }

    fn load_first_page(&self, controller: &Rc<RepositoryController>, keep: usize) {
        if !self.visible(controller) {
            self.stale.set(true);
            return;
        }
        self.stale.set(false);
        let ui = state_of(controller);
        ui.set_loading_more(false);
        let start = {
            let snapshot = controller.snapshot();
            let branches = snapshot.branches.as_deref().unwrap_or_default();
            let tags = snapshot.tags.as_deref().unwrap_or_default();
            let detached = matches!(
                snapshot.info.as_ref().map(|info| &info.head),
                Some(Head::Detached(_))
            );
            self.state.borrow().filter.start(RefSource {
                branches,
                tags,
                detached,
            })
        };
        let (generation, query) = {
            let mut state = self.state.borrow_mut();
            state.generation += 1;
            state.has_more = false;
            let Some(start) = start else {
                state.loading = false;
                drop(state);
                self.rows.replace(Vec::new());
                ui.set_loading(false);
                ui.set_status_text("".into());
                ui.set_empty_title("No commits".into());
                ui.set_empty_message("None of the shown branches has a commit yet.".into());
                return;
            };
            state.loading = true;
            state.start = start.clone();
            (
                state.generation,
                state.filter.query(start, 0, keep.max(PAGE_SIZE)),
            )
        };
        ui.set_loading(true);
        let repository = Arc::clone(controller.repository());
        let weak = self.controller.clone();
        let started = Instant::now();
        controller.spawn(
            move || repository.log(&query),
            move |result| {
                with_view(&weak, |view, controller| {
                    view.first_page_loaded(controller, generation, started, result);
                });
            },
        );
    }

    fn first_page_loaded(
        &self,
        controller: &Rc<RepositoryController>,
        generation: u64,
        started: Instant,
        result: gitrooter_git::Result<LogPage>,
    ) {
        if self.state.borrow().generation != generation {
            return;
        }
        let ui = state_of(controller);
        self.state.borrow_mut().loading = false;
        ui.set_loading(false);
        match result {
            Ok(page) => {
                tracing::info!(
                    rows = page.rows.len(),
                    elapsed_ms = started.elapsed().as_millis(),
                    "history loaded"
                );
                self.state.borrow_mut().has_more = page.has_more;
                self.replace_rows(controller, page.rows);
                let searching = self.state.borrow().filter.is_searching();
                ui.set_empty_title(
                    if searching {
                        "No matching commits"
                    } else {
                        "No commits"
                    }
                    .into(),
                );
                ui.set_empty_message(
                    if searching {
                        "Try another word, an author or the start of a SHA."
                    } else {
                        "There is nothing to show for this branch yet."
                    }
                    .into(),
                );
            }
            Err(error) => {
                tracing::warn!(%error, "could not load history");
                self.rows.replace(Vec::new());
                ui.set_empty_title("History is not available".into());
                ui.set_empty_message(error.to_string().into());
            }
        }
        self.fit_graph(controller);
        self.update_status(controller);
        self.sync_selection(controller);
        self.find_pending(controller);
    }

    pub(super) fn rows_shown(&self, controller: &Rc<RepositoryController>, end: usize) {
        if end + PREFETCH_ROWS >= self.rows.commit_count() {
            self.load_next_page(controller);
        }
    }

    pub(super) fn load_next_page(&self, controller: &Rc<RepositoryController>) {
        let (generation, query) = {
            let mut state = self.state.borrow_mut();
            if state.loading || !state.has_more {
                return;
            }
            state.loading = true;
            let loaded = self.rows.commit_count();
            let query = state
                .filter
                .query(state.start.clone(), loaded, page_size(loaded));
            (state.generation, query)
        };
        state_of(controller).set_loading_more(true);
        let repository = Arc::clone(controller.repository());
        let weak = self.controller.clone();
        let started = Instant::now();
        controller.spawn(
            move || repository.log(&query),
            move |result| {
                with_view(&weak, |view, controller| {
                    view.next_page_loaded(controller, generation, started, result);
                });
            },
        );
    }

    fn next_page_loaded(
        &self,
        controller: &Rc<RepositoryController>,
        generation: u64,
        started: Instant,
        result: gitrooter_git::Result<LogPage>,
    ) {
        if self.state.borrow().generation != generation {
            return;
        }
        state_of(controller).set_loading_more(false);
        self.state.borrow_mut().loading = false;
        match result {
            Ok(page) => {
                tracing::info!(
                    skip = self.rows.commit_count(),
                    rows = page.rows.len(),
                    elapsed_ms = started.elapsed().as_millis(),
                    "history page loaded"
                );
                self.state.borrow_mut().has_more = page.has_more;
                self.rows.append(page.rows);
                self.fit_graph(controller);
            }
            Err(error) => {
                tracing::warn!(%error, "could not load more history");
                self.state.borrow_mut().has_more = false;
                controller
                    .toasts()
                    .error("Could not load more history", &error.to_string(), "");
            }
        }
        self.update_status(controller);
        self.find_pending(controller);
    }

    fn update_status(&self, controller: &Rc<RepositoryController>) {
        let state = self.state.borrow();
        let rows = self.rows.commit_count();
        let noun = if state.filter.is_searching() {
            if rows == 1 { "match" } else { "matches" }
        } else if rows == 1 {
            "commit"
        } else {
            "commits"
        };
        let more = if state.has_more { "+" } else { "" };
        let text = if rows == 0 {
            String::new()
        } else {
            format!("{}{more} {noun}", grouped(rows))
        };
        state_of(controller).set_status_text(text.into());
    }
}

fn page_size(loaded: usize) -> usize {
    PAGE_SIZE.max(loaded / PAGE_GROWTH)
}

fn grouped(value: usize) -> String {
    let digits = value.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (position, digit) in digits.chars().enumerate() {
        if position > 0 && (digits.len() - position).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_grow_with_the_loaded_history() {
        assert_eq!(page_size(0), PAGE_SIZE);
        assert_eq!(page_size(1_500), PAGE_SIZE);
        assert_eq!(page_size(2_000), PAGE_SIZE);
        assert_eq!(page_size(40_000), 10_000);
    }

    #[test]
    fn counts_are_grouped_in_thousands() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1,000");
        assert_eq!(grouped(100_000), "100,000");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }
}
