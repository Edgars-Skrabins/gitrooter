use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::WorkspaceTab;

use crate::driver::{App, until};
use crate::fixture::Fixture;

type Finished = Pin<Box<dyn Future<Output = ()>>>;

fn head_branch(fixture: &Fixture) -> String {
    fixture.git(&["symbolic-ref", "--short", "HEAD"])
}

fn commit_on_feature(fixture: &Fixture, name: &str, contents: &str) {
    fixture.git(&["checkout", "-q", "feature"]);
    fixture.write(name, contents);
    fixture.commit("agent work");
    fixture.git(&["checkout", "-q", "main"]);
}

pub fn create_and_switch(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        window.show(WorkspaceTab::Branches).await;
        window.click("New branch").await;
        window.click_topmost("Name").await;
        window.type_text("feature").await;
        window.click_topmost("Create branch").await;
        assert_eq!(head_branch(&app.fixture), "main");
        window.click_topmost("Name").await;
        window.type_text("-two").await;
        window.click_topmost("Create branch").await;
        until("the new branch is checked out", || {
            head_branch(&app.fixture) == "feature-two"
        })
        .await;
        window.wait_for("Current branch feature-two").await;
        window.open_menu("main").await;
        window.click("Check out").await;
        window.wait_for("Current branch main").await;
        assert_eq!(head_branch(&app.fixture), "main");
    })
}

pub fn switch_with_changes(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        commit_on_feature(fixture, "notes.txt", "first\nby an agent\nthird\n");
        fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Branches).await;
        window.open_menu("feature").await;
        window.click("Check out").await;
        window.wait_for("Uncommitted changes").await;
        assert_eq!(head_branch(fixture), "main");
        window.click_topmost("Stash and check out").await;
        window.wait_for("Current branch feature").await;
        assert_eq!(fixture.read("notes.txt"), "first\nby an agent\nthird\n");
        assert_eq!(fixture.git(&["stash", "list"]).lines().count(), 1);
    })
}

pub fn merge(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        commit_on_feature(fixture, "agent.txt", "new\n");
        let window = app.open().await;
        window.show(WorkspaceTab::Branches).await;
        window.open_menu("feature").await;
        window.click("Merge into current…").await;
        window.click_topmost("Merge").await;
        window.wait_for("Merged").await;
        assert_eq!(fixture.read("agent.txt"), "new\n");
        assert_eq!(head_branch(fixture), "main");
    })
}

pub fn abort_a_conflicting_merge(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        commit_on_feature(fixture, "notes.txt", "first\nby an agent\nthird\n");
        fixture.edit_notes();
        fixture.commit("main work");
        let head = fixture.git(&["rev-parse", "HEAD"]);
        let window = app.open().await;
        window.show(WorkspaceTab::Branches).await;
        window.open_menu("feature").await;
        window.click("Merge into current…").await;
        window.click_topmost("Merge").await;
        window.wait_for("Merge in progress").await;
        window.click("Abort").await;
        window.click("Abort merge").await;
        window.wait_until_gone("Merge in progress").await;
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
        assert_eq!(fixture.git(&["status", "--porcelain"]), "");
    })
}

pub fn rebase(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        commit_on_feature(fixture, "agent.txt", "new\n");
        fixture.edit_notes();
        fixture.commit("main work");
        let window = app.open().await;
        window.show(WorkspaceTab::Branches).await;
        window.open_menu("feature").await;
        window.click("Rebase current onto…").await;
        window.click_topmost("Rebase").await;
        window.wait_for("Rebased").await;
        assert_eq!(
            fixture.git(&["rev-parse", "HEAD~1"]),
            fixture.git(&["rev-parse", "feature"])
        );
        assert_eq!(fixture.git(&["log", "-1", "--format=%s"]), "main work");
    })
}

pub fn delete_an_unmerged_branch(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        commit_on_feature(fixture, "agent.txt", "new\n");
        let exists = || !fixture.git(&["branch", "--list", "feature"]).is_empty();
        let window = app.open().await;
        window.show(WorkspaceTab::Branches).await;
        window.open_menu("feature").await;
        window.click("Delete…").await;
        window.wait_for("Delete it anyway").await;
        window.click("Delete").await;
        assert!(exists());
        window.click("Delete it anyway").await;
        window.click("Delete").await;
        until("the branch is gone", || !exists()).await;
    })
}

pub fn damaged_branch(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let heads = app.fixture.repository().join(".git/refs/heads");
        std::fs::write(heads.join("broken"), "").unwrap();
        let window = app.open().await;
        window.show(WorkspaceTab::Branches).await;
        window.wait_for("feature").await;
        assert!(!window.shows("broken"));
        assert!(!window.shows("Could not refresh the repository"));
    })
}

pub fn merge_with_conflicting_local_changes(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        commit_on_feature(fixture, "notes.txt", "first\nby an agent\nthird\n");
        fixture.git(&["config", "merge.autoStash", "true"]);
        fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Branches).await;
        window.open_menu("feature").await;
        window.click("Merge into current…").await;
        window.click_topmost("Merge").await;
        window.wait_for("Merge finished with conflicts").await;
        assert_eq!(window.tab(), WorkspaceTab::Changes);
        until("the conflict is shown", || {
            window.component().get_operation_conflicts() == 1
        })
        .await;
        assert_eq!(fixture.git(&["stash", "list"]).lines().count(), 1);
        assert_eq!(
            fixture.git(&["rev-parse", "HEAD"]),
            fixture.git(&["rev-parse", "feature"])
        );
    })
}
