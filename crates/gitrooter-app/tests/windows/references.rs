use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::WorkspaceTab;

use crate::driver::{App, until};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

pub fn create_and_delete_a_tag(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        let window = app.open().await;
        window.show(WorkspaceTab::Branches).await;
        window.open_menu("Tags").await;
        window.click("Create tag…").await;
        window.click_topmost("Name").await;
        window.type_text("v2").await;
        window.click_topmost("Create tag").await;
        window.wait_for("Tag created").await;
        assert_eq!(
            fixture.git(&["rev-parse", "v2"]),
            fixture.git(&["rev-parse", "HEAD"])
        );
        window.open_menu("v2").await;
        window.click("Delete locally…").await;
        window.click("Delete tag").await;
        until("the tag is gone", || fixture.git(&["tag"]).is_empty()).await;
    })
}

pub fn add_and_remove_a_remote(app: Rc<App>) -> Finished {
    Box::pin(async move {
        const URL: &str = "https://example.com/backup.git";
        let fixture = &app.fixture;
        let window = app.open().await;
        window.show(WorkspaceTab::Branches).await;
        window.open_menu("Remotes").await;
        window.click("Add remote…").await;
        window.click_topmost("Name").await;
        window.type_text("backup").await;
        window.click_topmost("URL").await;
        window.type_text(URL).await;
        window.click_topmost("Add remote").await;
        window.wait_for("Remote saved").await;
        assert_eq!(fixture.git(&["remote", "get-url", "backup"]), URL);
        window.open_menu("backup").await;
        window.click("Remove…").await;
        window.click("Remove remote").await;
        until("the remote is gone", || fixture.git(&["remote"]).is_empty()).await;
    })
}
