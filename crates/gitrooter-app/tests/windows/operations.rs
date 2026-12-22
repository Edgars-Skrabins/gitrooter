use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::WorkspaceTab;
use slint::platform::PointerEventButton;

use crate::driver::{App, Window, until};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

async fn open_menu(window: &Window, label: &str) {
    let position = window.wait_for(label).await.absolute_position();
    window
        .press_at(
            position.x + 5.0,
            position.y + 5.0,
            PointerEventButton::Right,
        )
        .await;
}

pub fn skip_an_empty_cherry_pick(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.git(&["checkout", "-q", "feature"]);
        fixture.write("notes.txt", "first\nwritten by an agent\nthird\n");
        fixture.commit("agent work");
        fixture.git(&["checkout", "-q", "main"]);
        fixture.edit_notes();
        fixture.commit("main work");
        let head = fixture.git(&["rev-parse", "HEAD"]);
        fixture.try_git(&["cherry-pick", "feature"]);
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click("Use ours").await;
        window.component().invoke_confirm_accepted();
        until("the conflict is resolved", || {
            window.component().get_operation_conflicts() == 0
        })
        .await;
        window.click("Continue").await;
        window.wait_for("Nothing left to cherry-pick").await;
        window.click("Skip").await;
        window.click("Skip commit").await;
        window.wait_for("Commit skipped").await;
        window.wait_until_gone("Cherry-pick in progress").await;
        assert!(!window.shows("Nothing left to cherry-pick"));
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    })
}

pub fn revert_a_merge(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.git(&["checkout", "-q", "feature"]);
        fixture.write("agent.txt", "new\n");
        fixture.commit("agent work");
        fixture.git(&["checkout", "-q", "main"]);
        fixture.git(&["merge", "-q", "--no-ff", "-m", "merged work", "feature"]);
        let first = fixture.git(&["rev-parse", "--short=7", "HEAD~1"]);
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        open_menu(&window, "merged work").await;
        window.click("Revert…").await;
        let question = window.component().get_confirm_message();
        assert!(
            question.contains(&format!("first parent {first}")),
            "{question}"
        );
        assert!(fixture.repository().join("agent.txt").exists());
        window.click("Revert").await;
        until("the merge is reverted", || {
            fixture.git(&["log", "-1", "--format=%s"]) == "Revert \"merged work\""
        })
        .await;
        assert!(!fixture.repository().join("agent.txt").exists());
    })
}
