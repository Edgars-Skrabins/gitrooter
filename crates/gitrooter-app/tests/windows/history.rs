use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::{HistoryViewState, WorkspaceTab};
use slint::{ComponentHandle, Model};

use crate::driver::{App, Window, settle, until};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

const COMMITS: usize = 3_000;
const SEARCH: &str = "Search message, author or SHA";

fn state(window: &Window) -> HistoryViewState<'_> {
    window.component().global::<HistoryViewState>()
}

fn subjects(window: &Window) -> Vec<String> {
    state(window)
        .get_rows()
        .iter()
        .map(|row| row.subject.into())
        .collect()
}

async fn wait_for_status(window: &Window, status: &str) {
    until(&format!("the history shows {status:?}"), || {
        state(window).get_status_text() == status
    })
    .await;
}

async fn scroll_to_the_end(window: &Window) {
    loop {
        let state = state(window);
        let height = state.get_row_height() * state.get_rows().row_count() as f32;
        state.set_scroll_y((window.height() / 2.0 - height).min(0.0));
        if !state.get_status_text().contains('+') {
            return;
        }
        settle().await;
    }
}

pub fn pages(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.add_commits(COMMITS);
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        wait_for_status(&window, "500+ commits").await;
        scroll_to_the_end(&window).await;
        wait_for_status(&window, "3,002 commits").await;
        let expected = app.fixture.git(&["log", "--format=%s"]);
        assert_eq!(subjects(&window), expected.lines().collect::<Vec<_>>());
        let scroll = state(&window).get_scroll_y();
        app.fixture.write("notes.txt", "newer\n");
        app.fixture.commit("newest commit");
        wait_for_status(&window, "3,003 commits").await;
        assert_eq!(subjects(&window)[0], "newest commit");
        let moved = scroll - state(&window).get_scroll_y();
        assert_eq!(moved, state(&window).get_row_height());
    })
}

pub fn search(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.add_commits(COMMITS);
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        wait_for_status(&window, "500+ commits").await;
        window.click("change 2990").await;
        window.click(SEARCH).await;
        window.type_text("change 1").await;
        wait_for_status(&window, "500+ matches").await;
        window.type_text("99").await;
        wait_for_status(&window, "11 matches").await;
        assert!(
            subjects(&window)
                .iter()
                .all(|subject| subject.starts_with("change 199"))
        );
        assert_eq!(state(&window).get_selected_index(), -1);
        window.type_text("9").await;
        wait_for_status(&window, "1 match").await;
        window.click("change 1999").await;
        assert_eq!(state(&window).get_selected_index(), 0);
        window.click(SEARCH).await;
        window.type_text("x").await;
        window.wait_for("No matching commits").await;
        assert!(subjects(&window).is_empty());
    })
}

pub fn unloaded_commit(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.add_commits(COMMITS);
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        wait_for_status(&window, "500+ commits").await;
        let first = app.fixture.git(&["rev-list", "--max-parents=0", "HEAD"]);
        window
            .controller
            .select_history_commit(first.parse().unwrap());
        wait_for_status(&window, "3,002 commits").await;
        assert_eq!(state(&window).get_selected_index(), 3_001);
    })
}
