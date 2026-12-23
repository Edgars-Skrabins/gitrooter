use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::{FileViewState, WorkspaceTab};
use slint::ComponentHandle;
use slint::platform::{Key, PointerEventButton};

use crate::driver::{App, Window, settle};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

const OPEN: &str = "File history and blame";
const UNCOMMITTED: &str = "Not committed yet";

async fn press_line(window: &Window, line: &str, button: PointerEventButton) {
    let position = window.wait_for(line).await.absolute_position();
    window
        .press_at(position.x + 40.0, position.y + 8.0, button)
        .await;
}

fn description(window: &Window, line: &str) -> String {
    let element = window.find(line).unwrap();
    element.accessible_description().unwrap().into()
}

pub fn history_and_blame(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.git(&["mv", "notes.txt", "renamed.txt"]);
        app.fixture.commit("third commit");
        app.fixture
            .write("renamed.txt", "first\nchanged in history\nedited here\n");
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click(OPEN).await;
        window.wait_for("File renamed.txt").await;
        window.wait_for("Working copy").await;
        window.wait_for("first commit").await;
        assert!(!window.shows(OPEN));
        window.press(Key::DownArrow).await;
        window.wait_for("changed in history").await;
        window.wait_for("second").await;
        window.click("Blame").await;
        window.wait_for("edited here").await;
        assert_eq!(description(&window, "edited here"), UNCOMMITTED);
        assert!(description(&window, "first").starts_with("first commit"));
        press_line(&window, "first", PointerEventButton::Left).await;
        window.wait_for("third commit").await;
        let selected = window.wait_for("first commit").await;
        assert_eq!(selected.accessible_item_selected(), Some(true));
        window.press(Key::Escape).await;
        window.wait_until_gone("File renamed.txt").await;
        assert_eq!(window.tab(), WorkspaceTab::Changes);
        window.wait_for(OPEN).await;
    })
}

pub fn blame_before_a_commit(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        window.click("second commit").await;
        window.wait_for(OPEN).await;
        settle().await;
        window.click(OPEN).await;
        window.wait_for("File notes.txt").await;
        window.click("Blame").await;
        press_line(&window, "changed in history", PointerEventButton::Right).await;
        window.click("Blame before this commit").await;
        window.wait_for("second").await;
        window.wait_until_gone("changed in history").await;
        window.press(Key::Escape).await;
        window.wait_for("changed in history").await;
        window.press(Key::Escape).await;
        window.wait_until_gone("File notes.txt").await;
    })
}

pub fn blame_keeps_its_place(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_long_file();
        app.fixture.commit("third commit");
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        window.click("third commit").await;
        window.wait_for(OPEN).await;
        settle().await;
        window.click(OPEN).await;
        window.click("Blame").await;
        window.wait_for("line 1 edited").await;
        let scroll = |to: Option<f32>| {
            let view = window.component().global::<FileViewState>();
            if let Some(to) = to {
                view.set_blame_scroll(to);
            }
            view.get_blame_scroll()
        };
        scroll(Some(-2000.0));
        window.wait_for("line 100 edited").await;
        press_line(&window, "line 100 edited", PointerEventButton::Right).await;
        window.click("Blame before this commit").await;
        window.wait_for("line 100").await;
        assert_eq!(scroll(None), -2000.0);
        window.press(Key::Escape).await;
        window.wait_for("line 100 edited").await;
        assert_eq!(scroll(None), -2000.0);
    })
}

pub fn blame_follows_the_working_copy(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click(OPEN).await;
        window.click("Blame").await;
        window.wait_for("edited here").await;
        app.fixture
            .write("notes.txt", "first\nedited again\nthird\n");
        window.wait_for("edited again").await;
        app.fixture.commit("third commit");
        window.click("History").await;
        window.wait_for("third commit").await;
    })
}
