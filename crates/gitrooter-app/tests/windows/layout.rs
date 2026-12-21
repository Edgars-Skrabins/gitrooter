use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::WorkspaceTab;
use i_slint_backend_testing::AccessibleRole;

use crate::driver::{App, Window};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

fn assert_buttons_fit(window: &Window, tab: WorkspaceTab) {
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
