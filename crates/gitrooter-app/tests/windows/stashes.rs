use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::WorkspaceTab;

use crate::driver::{App, until};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

pub fn save_apply_and_drop(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.edit_notes();
        let window = app.open().await;
        window.click("Stash").await;
        window.click_topmost("Message").await;
        window.type_text("half done").await;
        window.click_topmost("Stash").await;
        window.wait_for("Changes stashed").await;
        assert!(!fixture.read("notes.txt").contains("edited here"));
        assert!(fixture.git(&["stash", "list"]).contains("half done"));
        window.show(WorkspaceTab::Stashes).await;
        window.click("half done").await;
        window.click("Apply").await;
        window.wait_for("Stash applied").await;
        assert!(fixture.read("notes.txt").contains("edited here"));
        window.open_menu("half done").await;
        window.click("Drop…").await;
        assert!(fixture.git(&["stash", "list"]).contains("half done"));
        window.click_topmost("Drop stash").await;
        until("the stash is gone", || {
            fixture.git(&["stash", "list"]).is_empty()
        })
        .await;
        assert!(fixture.read("notes.txt").contains("edited here"));
    })
}

pub fn conflicting_pop(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.stash_notes();
        fixture.edit_notes();
        fixture.commit("main work");
        let window = app.open().await;
        window.show(WorkspaceTab::Stashes).await;
        window.click("saved work").await;
        window.click("Pop").await;
        until("the conflict is shown", || {
            window.component().get_operation_conflicts() == 1
        })
        .await;
        assert!(fixture.git(&["stash", "list"]).contains("saved work"));
    })
}
