use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::WorkspaceTab;
use i_slint_backend_testing::AccessibleRole;

use crate::driver::{App, Window};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

pub fn assert_buttons_fit(window: &Window, tab: WorkspaceTab) {
    let limit = window.width();
    for element in window.elements() {
        if !matches!(
            element.accessible_role(),
            Some(AccessibleRole::Button | AccessibleRole::Tab)
        ) {
            continue;
        }
        let right = element.absolute_position().x + element.size().width;
        assert!(
            right <= limit,
            "{:?} ends at {right} of {limit} in {tab:?}",
            element.accessible_label()
        );
    }
}

pub fn buttons_fit(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        app.fixture.add_worktree();
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        window.click("second commit").await;
        window.wait_for("Diff options").await;
        assert_buttons_fit(&window, WorkspaceTab::History);
        window.click("Show details on the right").await;
        assert_buttons_fit(&window, WorkspaceTab::History);
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("Stage hunk").await;
        assert_buttons_fit(&window, WorkspaceTab::Changes);
        window.show(WorkspaceTab::Worktrees).await;
        window.wait_for("Open folder").await;
        assert_buttons_fit(&window, WorkspaceTab::Worktrees);
    })
}

pub fn many_worktrees(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.add_worktrees(8);
        let window = app.open().await;
        window.show(WorkspaceTab::Worktrees).await;
        window.wait_for("agent-8").await;
        let row = window.elements().into_iter().rfind(|element| {
            element.accessible_role() == Some(AccessibleRole::ListItem)
                && element
                    .accessible_label()
                    .is_some_and(|label| label == "agent-8")
        });
        let row = row.unwrap();
        let bottom = row.absolute_position().y + row.size().height;
        assert!(bottom <= window.height(), "the last row ends at {bottom}");
        window
            .hover(row.absolute_position().x + 60.0, bottom - 20.0)
            .await;
        let path = app.fixture.repository().with_file_name("agent-8");
        window.wait_for(&path.display().to_string()).await;
    })
}

pub fn diff_options(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("Diff options").await;
        assert!(!window.shows("Ignore whitespace"));
        window.resize(1900.0, 1000.0).await;
        window.wait_for("Ignore whitespace").await;
        assert!(!window.shows("Diff options"));
        window.resize(1100.0, 720.0).await;
        window.wait_for("Diff options").await;
    })
}

pub fn broken_repository(app: Rc<App>) -> Finished {
    Box::pin(async move {
        const NOTICE: &str = "Could not refresh the repository";
        let window = app.open().await;
        window.wait_for("feature").await;
        let config = app.fixture.repository().join(".git").join("config");
        let working = std::fs::read(&config).unwrap();
        std::fs::write(&config, "[broken").unwrap();
        app.fixture.write("notes.txt", "changed\n");
        window.wait_for(NOTICE).await;
        std::fs::write(&config, working).unwrap();
        app.fixture.write("notes.txt", "changed again\n");
        window.wait_until_gone(NOTICE).await;
    })
}

pub fn narrow_window(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.resize(900.0, 480.0).await;
        for tab in [
            WorkspaceTab::History,
            WorkspaceTab::Changes,
            WorkspaceTab::Worktrees,
        ] {
            window.show(tab).await;
            assert_buttons_fit(&window, tab);
        }
    })
}
