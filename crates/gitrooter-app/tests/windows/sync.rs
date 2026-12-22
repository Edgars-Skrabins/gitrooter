use std::pin::Pin;
use std::rc::Rc;

use crate::driver::{App, until};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

pub fn fetch_pull_and_push(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.add_remote();
        fixture.push_from_elsewhere("agent.txt", "new\n");
        let window = app.open().await;
        window.click("Fetch").await;
        window.click_topmost("Fetch").await;
        window.wait_for("Fetched").await;
        until("the new commit is counted", || {
            window.component().get_behind() == 1
        })
        .await;
        assert!(!fixture.repository().join("agent.txt").exists());
        window.click("Pull").await;
        window.click_topmost("Pull").await;
        window.wait_for("Pulled").await;
        assert_eq!(fixture.read("agent.txt"), "new\n");
        fixture.edit_notes();
        fixture.commit("local work");
        until("the local commit is counted", || {
            window.component().get_ahead() == 1
        })
        .await;
        window.click("Push").await;
        window.click_topmost("Push").await;
        window.wait_for("Pushed").await;
        assert_eq!(fixture.remote_head(), fixture.git(&["rev-parse", "HEAD"]));
    })
}

pub fn rejected_push(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.add_remote();
        fixture.push_from_elsewhere("agent.txt", "new\n");
        let theirs = fixture.remote_head();
        fixture.edit_notes();
        fixture.commit("local work");
        let window = app.open().await;
        window.click("Push").await;
        window.click_topmost("Push").await;
        window.wait_for("Push failed").await;
        assert_eq!(fixture.remote_head(), theirs);
    })
}

pub fn unreachable_remote(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.add_remote();
        fixture.git(&["remote", "set-url", "origin", "../missing.git"]);
        let window = app.open().await;
        window.click("Fetch").await;
        window.click_topmost("Fetch").await;
        window.wait_for("Fetch failed").await;
        until("fetching ends", || !window.component().get_fetch_running()).await;
    })
}
