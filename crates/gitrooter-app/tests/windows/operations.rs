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
