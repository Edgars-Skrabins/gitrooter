use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::{DiffPanes, WorkspaceTab};
use slint::{ComponentHandle, Model};

use crate::driver::{App, Window, until};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

async fn open_settings(window: &Window) {
    window.click("More").await;
    window.click("Repository settings…").await;
    window.wait_for("Author email").await;
}

pub fn repository_settings(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        open_settings(&window).await;
        window.click_topmost("Author name").await;
        window.control("a").await;
        window.type_text("Work Dana").await;
        window.click_topmost("Diff context").await;
        window.type_text("101").await;
        window.click("Purple tab colour").await;
        window.click("Save").await;
        window
            .wait_for("Diff context must be a whole number from 0 to 100, or empty.")
            .await;
        window.click_topmost("Diff context").await;
        window.control("a").await;
        window.type_text("7").await;
        window.click("Save").await;
        window.wait_until_gone("Author email").await;
        assert_eq!(
            app.fixture.git(&["config", "--local", "user.name"]),
            "Work Dana"
        );
        let context = || {
            let panes = window.component().global::<DiffPanes>().get_panes();
            panes.row_data(1).unwrap().context_lines
        };
        until("the diff has more context", || context() == 7).await;
        open_settings(&window).await;
        window.click_topmost("Diff context").await;
        window.control("a").await;
        window.press(slint::platform::Key::Delete).await;
        window.click("Save").await;
        window.wait_until_gone("Author email").await;
        until("the general setting is back", || context() == 3).await;
    })
}

pub fn small_window(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        window.resize(900.0, 480.0).await;
        open_settings(&window).await;
        for label in ["Save", "Cancel"] {
            let button = window.wait_for(label).await;
            let bottom = button.absolute_position().y + button.size().height;
            assert!(bottom <= window.height(), "{label} ends at {bottom}");
        }
    })
}
