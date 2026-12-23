use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::WorkspaceTab;
use slint::platform::PointerEventButton;

use crate::driver::{App, Window, settle};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

const HISTORY_LINE: &str = "changed in history";
const EDITED_LINE: &str = "edited here";
const AGENT_LINE: &str = "written by an agent";
const STASHED_LINE: &str = "kept in a stash";

async fn assert_only(window: &Window, line: &str) {
    window.wait_for(line).await;
    for other in [HISTORY_LINE, EDITED_LINE, AGENT_LINE, STASHED_LINE] {
        let removed = other == HISTORY_LINE;
        assert!(
            other == line || removed || !window.shows(other),
            "{other:?} is shown next to {line:?}"
        );
    }
}

fn split_selected(window: &Window) -> Option<bool> {
    window.find("Split")?.accessible_item_selected()
}

pub fn separate_between_screens(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.stash_notes();
        app.fixture.edit_notes();
        app.fixture.add_worktree();
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        window.click("second commit").await;
        assert_only(&window, HISTORY_LINE).await;
        window.show(WorkspaceTab::Changes).await;
        assert_only(&window, EDITED_LINE).await;
        window.show(WorkspaceTab::Worktrees).await;
        window.click("agent").await;
        assert_only(&window, AGENT_LINE).await;
        window.show(WorkspaceTab::Stashes).await;
        assert_only(&window, STASHED_LINE).await;
        for (tab, line) in [
            (WorkspaceTab::History, HISTORY_LINE),
            (WorkspaceTab::Changes, EDITED_LINE),
            (WorkspaceTab::Worktrees, AGENT_LINE),
            (WorkspaceTab::Stashes, STASHED_LINE),
        ] {
            window.show(tab).await;
            assert_only(&window, line).await;
        }
    })
}

pub fn remembered_choices(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for(EDITED_LINE).await;
        assert_eq!(split_selected(&window), Some(false));
        window.click("Split").await;
        assert_eq!(split_selected(&window), Some(true));
        window.show(WorkspaceTab::Worktrees).await;
        window.wait_for(EDITED_LINE).await;
        assert_eq!(split_selected(&window), Some(false));
        let window = app.restart().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for(EDITED_LINE).await;
        assert_eq!(split_selected(&window), Some(true));
    })
}

pub fn line_selection(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        let line = window.wait_for(EDITED_LINE).await;
        assert!(!window.shows("Copy"));
        let start = line.absolute_position();
        window.click_at(start.x + 10.0, start.y + 8.0).await;
        window.wait_for("Copy").await;
        window.wait_for("Stage 1 line").await;
        window.click("Clear selection").await;
        window.wait_until_gone("Copy").await;
        window.wait_until_gone("Stage 1 line").await;
        line.mock_single_click(PointerEventButton::Left);
        settle().await;
    })
}

pub fn scroll_position(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_long_file();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        let line = window.wait_for("line 5").await;
        line.scroll(0.0, -1000.0);
        settle().await;
        window.wait_until_gone("line 5").await;
        window.show(WorkspaceTab::Worktrees).await;
        window.wait_for("line 5").await;
        window.show(WorkspaceTab::Changes).await;
        settle().await;
        assert!(!window.shows("line 5"));
    })
}

pub fn copied_path(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click("Copy file path").await;
        window.show(WorkspaceTab::Branches).await;
        window.control("f").await;
        window.control("v").await;
        window.wait_for("Nothing matches “notes.txt”").await;
    })
}

pub fn collapsed_files(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Worktrees).await;
        window.wait_for(EDITED_LINE).await;
        window.click("Collapse file").await;
        window.wait_until_gone(EDITED_LINE).await;
        window.click("Expand file").await;
        window.wait_for(EDITED_LINE).await;
    })
}

pub fn changed_line_endings(app: Rc<App>) -> Finished {
    Box::pin(async move {
        const TO_WINDOWS: &str = "Only the line endings differ: LF (Unix) is now CRLF (Windows)";
        app.fixture
            .write("notes.txt", "first\r\nchanged in history\r\nthird\r\n");
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for(TO_WINDOWS).await;
        window.wait_for("Stage hunk").await;
        app.fixture
            .write("notes.txt", "first\r\nedited here\r\nthird\r\n");
        window.wait_until_gone(TO_WINDOWS).await;
        window
            .wait_for("Line endings changed too: LF (Unix) is now CRLF (Windows)")
            .await;
    })
}

pub fn branch_contents(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.git(&["checkout", "-q", "feature"]);
        fixture.write("agent.txt", "written by an agent\n");
        fixture.commit("agent work");
        fixture.git(&["checkout", "-q", "main"]);
        let window = app.open().await;
        window.show(WorkspaceTab::Branches).await;
        window.click("feature").await;
        window.wait_for("1 commit not in main").await;
        window.wait_for("All changes").await;
        window.wait_for(AGENT_LINE).await;
        window.click("agent work").await;
        window.wait_for(AGENT_LINE).await;
        window.click("main").await;
        window.wait_for("Latest commits").await;
        window.wait_until_gone(AGENT_LINE).await;
    })
}
