use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::WorkspaceTab;
use slint::platform::Key;

use crate::driver::App;

type Finished = Pin<Box<dyn Future<Output = ()>>>;

pub fn after_tabs(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        window.click("second commit").await;
        window.show(WorkspaceTab::Worktrees).await;
        window.click("Filter worktrees").await;
        window.show(WorkspaceTab::History).await;
        window.show(WorkspaceTab::Changes).await;
        window.click("History").await;
        window.show(WorkspaceTab::Changes).await;
    })
}

pub fn after_dialogs(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.add_remote();
        app.fixture.write("new.txt", "new\n");
        app.fixture.commit("third commit");
        let window = app.open().await;
        window.click("Push").await;
        window.wait_for("Force with lease").await;
        window.press(Key::Return).await;
        window.wait_until_gone("Force with lease").await;
        window.show(WorkspaceTab::Worktrees).await;
        window.click("Branch").await;
        window.wait_for("Create branch").await;
        window.press(Key::Escape).await;
        window.show(WorkspaceTab::History).await;
    })
}

pub fn confirmation_focus(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click("notes.txt").await;
        window.press(Key::Delete).await;
        window.wait_for("Discard changes?").await;
        window.press(Key::Return).await;
        window.wait_until_gone("Discard changes?").await;
        assert!(app.fixture.git(&["diff"]).contains("edited here"));
        window.show(WorkspaceTab::History).await;
    })
}

pub fn filter(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        window.control("f").await;
        window.type_text("nowhere").await;
        window.wait_for("Nothing matches “nowhere”").await;
        assert!(window.shows("Worktrees"));
        assert!(!window.shows("Branches"));
    })
}
