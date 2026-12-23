use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::WorkspaceTab;
use slint::platform::Key;

use crate::driver::{App, Window};
use crate::github::Stack;
use crate::layout::assert_buttons_fit;

type Finished = Pin<Box<dyn Future<Output = ()>>>;

const OPEN: &str = "File history and blame";

fn description(window: &Window, label: &str) -> String {
    let element = window.find(label).unwrap();
    element.accessible_description().unwrap().into()
}

pub fn read_a_stack(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let stack = Stack::new(&app.fixture);
        let server = app.wait_on(stack.serve());
        app.use_github(server.uri(), Some("gho_test"));
        let window = app.open().await;
        window.show(WorkspaceTab::PullRequests).await;
        window.wait_for("Add logout").await;
        assert!(description(&window, "Add logout").ends_with("in agent"));
        window.click("Add logout").await;
        window.wait_for("Overview").await;
        window.wait_for("Ready to merge").await;
        window.wait_for("hubot").await;
        window.wait_for("logout in agent").await;
        window.wait_for("Same commit as the pull request").await;
        window.wait_for("Comment by hubot").await;
        window.click("Commits 1").await;
        window.wait_for("added logout button").await;
        window.wait_for("logout button").await;
        window.press(Key::UpArrow).await;
        window.click("Files 1").await;
        window.wait_for("login form").await;
        window.click(OPEN).await;
        window.wait_for("File notes.txt").await;
        window.wait_for("added login form").await;
        window.press(Key::Escape).await;
        window.click("Overview").await;
        window.click("Show worktree").await;
        assert_eq!(window.tab(), WorkspaceTab::Worktrees);
        window.click("Show pull request #2 Open").await;
        assert_eq!(window.tab(), WorkspaceTab::PullRequests);
        window.press(Key::DownArrow).await;
        window.wait_for("#1").await;
        window.wait_for("Next in the stack").await;
    })
}

pub fn narrow_window(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let stack = Stack::new(&app.fixture);
        let server = app.wait_on(stack.serve());
        app.use_github(server.uri(), Some("gho_test"));
        let window = app.open().await;
        window.resize(900.0, 600.0).await;
        window.show(WorkspaceTab::PullRequests).await;
        window.click("Add logout").await;
        window.wait_for("Ready to merge").await;
        assert_buttons_fit(&window, WorkspaceTab::PullRequests);
        window.click("Commits 1").await;
        window.wait_for("logout button").await;
        assert_buttons_fit(&window, WorkspaceTab::PullRequests);
        window.click("Files 1").await;
        window.wait_for("logout button").await;
        assert_buttons_fit(&window, WorkspaceTab::PullRequests);
        window.show(WorkspaceTab::Worktrees).await;
        window.click("agent").await;
        window.wait_for("Show pull request #2 Open").await;
        assert_buttons_fit(&window, WorkspaceTab::Worktrees);
    })
}

pub fn filter_and_scopes(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let stack = Stack::new(&app.fixture);
        app.fixture.git(&["branch", "-q", "-D", "login"]);
        let server = app.wait_on(stack.serve());
        app.use_github(server.uri(), Some("gho_test"));
        let window = app.open().await;
        window.show(WorkspaceTab::PullRequests).await;
        window.wait_for("Add login").await;
        window.wait_for("2 pull requests").await;
        window.click("Local").await;
        window.wait_until_gone("Add login").await;
        assert!(window.shows("Add logout"));
        window.click("Open").await;
        window.wait_for("Add login").await;
        window.click("Filter pull requests").await;
        window.type_text("#1").await;
        window.wait_until_gone("Add logout").await;
        assert!(window.shows("Add login"));
    })
}

pub fn without_a_token(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.use_github("http://127.0.0.1:9".to_owned(), None);
        let window = app.open().await;
        window.show(WorkspaceTab::PullRequests).await;
        window.wait_for("Not on GitHub").await;
        Stack::new(&app.fixture);
        window.wait_for("Pull requests need an access token").await;
        window.click("Show accounts").await;
        window.wait_for("Add account").await;
    })
}
