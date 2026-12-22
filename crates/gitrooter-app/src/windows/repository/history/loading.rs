use std::sync::Arc;
use std::time::{Duration, Instant};

use gitrooter_git::{CancelFlag, GraphRow, Head, LogPart, LogReader, Result};
use tokio::sync::mpsc::unbounded_channel;

use crate::requests::Request;
use crate::tasks::receive_on_ui;
use crate::windows::repository::history::anchor::{anchor_shift, first_visible, shifted_scroll};
use crate::windows::repository::history::query::RefSource;
use crate::windows::repository::history::{HistoryView, SPLITTER_PREFIX, with_view};

const PAGE_SIZE: usize = 500;
const PAGE_GROWTH: usize = 4;
const PREFETCH_ROWS: usize = 200;
const MIN_LANES: usize = 6;
const MAX_LANES: usize = 12;
const RELEASE_DELAY: Duration = Duration::from_secs(30);

struct Page {
    request: Request,
    limit: usize,
    is_first: bool,
    is_gradual: bool,
}

enum PageEvent {
    Part(LogPart),
    Finished(Result<(Box<LogReader>, bool)>),
}

impl HistoryView {
    fn fit_graph(&self) {
        let resized = self
            .workspace
            .window_state()
            .splitter_positions
            .contains_key(&format!("{SPLITTER_PREFIX}graph"));
        if resized {
            return;
        }
        let lanes = self.rows.lane_count().clamp(MIN_LANES, MAX_LANES);
        let ui = self.ui();
        ui.set_graph_width(lanes as f32 * ui.get_lane_width());
    }

    pub(super) fn reload(&self) {
        let keep = self.rows.commit_count();
        self.load_first_page(keep);
    }

    pub(super) fn restart(&self) {
        self.ui().set_scroll_y(0.0);
        self.state.borrow_mut().shown_end = 0;
        self.update_uncommitted();
        self.load_first_page(0);
    }

    fn replace_rows(&self, commits: Vec<GraphRow>) {
        let first = self.first_visible_commit();
        let before = self.rows.ids();
        self.rows.replace(commits);
        if let Some(shift) = anchor_shift(&before, &self.rows.ids(), first) {
            self.shift_scroll(shift);
        }
    }

    fn first_visible_commit(&self) -> usize {
        let ui = self.ui();
        first_visible(ui.get_scroll_y(), ui.get_row_height()).saturating_sub(self.rows.offset())
    }

    pub(super) fn shift_scroll(&self, rows: isize) {
        let ui = self.ui();
        let scroll = ui.get_scroll_y();
        let shifted = shifted_scroll(scroll, ui.get_row_height(), rows);
        if shifted != scroll {
            ui.set_scroll_y(shifted);
        }
    }

    fn load_first_page(&self, keep: usize) {
        if !self.visible() {
            self.stale.set(true);
            return;
        }
        self.stale.set(false);
        let ui = self.ui();
        ui.set_loading_more(false);
        let start = {
            let snapshot = self.workspace.snapshot();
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
        let (request, query) = {
            let mut state = self.state.borrow_mut();
            state.reading.cancel();
            state.reader = None;
            let request = state.pages.start();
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
            (request, state.filter.query(start))
        };
        ui.set_loading(true);
        let repository = Arc::clone(&self.workspace.repository);
        let page = Page {
            request,
            limit: keep.max(PAGE_SIZE),
            is_first: true,
            is_gradual: keep == 0,
        };
        self.read_page(page, move || repository.read_log(&query));
    }

    fn read_page(&self, page: Page, open: impl FnOnce() -> Result<LogReader> + Send + 'static) {
        let cancel = CancelFlag::new();
        self.state.borrow_mut().reading = cancel.clone();
        let stopped = cancel.or(&self.workspace.closing);
        let (sender, receiver) = unbounded_channel();
        let weak = self.this.clone();
        let started = Instant::now();
        let mut replaces = page.is_first;
        receive_on_ui(receiver, move |event| {
            with_view(&weak, |view| {
                if !page.request.is_latest() {
                    return;
                }
                match event {
                    PageEvent::Part(part) => {
                        view.show_part(part, replaces);
                        replaces = false;
                    }
                    PageEvent::Finished(result) => {
                        if replaces {
                            view.replace_rows(Vec::new());
                        }
                        tracing::info!(
                            rows = view.rows.commit_count(),
                            elapsed_ms = started.elapsed().as_millis(),
                            "history page read"
                        );
                        view.page_finished(page.is_first, result);
                    }
                }
            });
        });
        self.workspace.spawn(
            move || {
                let result = open().and_then(|mut reader| {
                    let mut whole = Vec::new();
                    let has_more = reader.read(page.limit, &stopped, |part| {
                        if page.is_gradual {
                            sender.send(PageEvent::Part(part)).ok();
                        } else {
                            part.append_to(&mut whole);
                        }
                    })?;
                    if !whole.is_empty() {
                        let part = LogPart {
                            previous_edges: None,
                            rows: whole,
                        };
                        sender.send(PageEvent::Part(part)).ok();
                    }
                    Ok((Box::new(reader), has_more))
                });
                sender.send(PageEvent::Finished(result)).ok();
            },
            |()| {},
        );
    }

    fn show_part(&self, part: LogPart, replaces: bool) {
        if replaces {
            self.replace_rows(part.rows);
        } else {
            self.rows.append(part);
        }
        self.ui().set_loading_more(true);
        self.update_status();
        self.sync_selection();
    }

    fn page_finished(&self, is_first: bool, result: Result<(Box<LogReader>, bool)>) {
        let result = result.map(|(reader, has_more)| {
            let mut state = self.state.borrow_mut();
            state.has_more = has_more;
            state.reader = has_more.then_some(*reader);
        });
        self.state.borrow_mut().loading = false;
        self.ui().set_loading_more(false);
        self.release_later();
        if is_first {
            self.first_page_loaded(result);
        } else {
            self.next_page_loaded(result);
        }
        let shown_end = self.state.borrow().shown_end;
        self.rows_shown(shown_end);
    }

    fn release_later(&self) {
        let weak = self.this.clone();
        self.release_timer
            .start(slint::TimerMode::SingleShot, RELEASE_DELAY, move || {
                with_view(&weak, |view| {
                    if let Some(reader) = view.state.borrow_mut().reader.as_mut() {
                        reader.release();
                    }
                });
            });
    }

    fn first_page_loaded(&self, result: Result<()>) {
        let ui = self.ui();
        ui.set_loading(false);
        match result {
            Ok(()) => {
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
        self.fit_graph();
        self.update_status();
        self.sync_selection();
        self.find_pending();
    }

    pub(super) fn rows_shown(&self, end: usize) {
        self.state.borrow_mut().shown_end = end;
        if end + PREFETCH_ROWS >= self.rows.commit_count() {
            self.load_next_page();
        }
    }

    pub(super) fn load_next_page(&self) {
        let (page, reader) = {
            let mut state = self.state.borrow_mut();
            if state.loading || !state.has_more {
                return;
            }
            let Some(reader) = state.reader.take() else {
                return;
            };
            state.loading = true;
            let page = Page {
                request: state.pages.current(),
                limit: page_size(self.rows.commit_count()),
                is_first: false,
                is_gradual: true,
            };
            (page, reader)
        };
        self.ui().set_loading_more(true);
        self.read_page(page, move || Ok(reader));
    }

    fn next_page_loaded(&self, result: Result<()>) {
        match result {
            Ok(()) => self.fit_graph(),
            Err(error) => {
                tracing::warn!(%error, "could not load more history");
                self.state.borrow_mut().has_more = false;
                self.workspace
                    .toasts
                    .error("Could not load more history", &error.to_string(), "");
            }
        }
        self.update_status();
        self.find_pending();
    }

    fn update_status(&self) {
        let state = self.state.borrow();
        let rows = self.rows.commit_count();
        let noun = if state.filter.is_searching() {
            if rows == 1 { "match" } else { "matches" }
        } else if rows == 1 {
            "commit"
        } else {
            "commits"
        };
        let more = if state.has_more || state.loading {
            "+"
        } else {
            ""
        };
        let text = if rows == 0 {
            String::new()
        } else {
            format!("{}{more} {noun}", grouped(rows))
        };
        self.ui().set_status_text(text.into());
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
