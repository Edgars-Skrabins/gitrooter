use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::WorkspaceTab;

use crate::driver::{App, until};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

pub fn stage_hunk(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click("Stage hunk").await;
        until("the hunk is staged", || {
            app.fixture
                .git(&["diff", "--cached"])
                .contains("edited here")
        })
        .await;
        window.wait_for("Unstage hunk").await;
        assert_eq!(app.fixture.git(&["diff"]), "");
    })
}

pub fn commit(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click("Stage file").await;
        window.wait_for("Unstage file").await;
        window.click("Summary (required)").await;
        window.type_text("written in a test").await;
        window.click("Commit 1 file").await;
        until("the commit exists", || {
            app.fixture.git(&["log", "-1", "--format=%s"]) == "written in a test"
        })
        .await;
        window.wait_for("No local changes").await;
        window.show(WorkspaceTab::History).await;
        window.wait_for("written in a test").await;
    })
}
