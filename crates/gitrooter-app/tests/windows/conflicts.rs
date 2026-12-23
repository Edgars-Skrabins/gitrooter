use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::WorkspaceTab;

use crate::driver::{App, until};
use crate::layout::assert_buttons_fit;

type Finished = Pin<Box<dyn Future<Output = ()>>>;

const SAVE: &str = "Save and mark resolved";

fn start_merge(app: &App) {
    let fixture = &app.fixture;
    let write = |first: &str, last: &str| {
        let middle: String = (1..=20).map(|line| format!("line {line}\n")).collect();
        fixture.write("page.txt", &format!("{first}\n{middle}{last}\n"));
    };
    write("start", "end");
    fixture.commit("added page");
    fixture.git(&["checkout", "-q", "-b", "agent"]);
    write("agent start", "agent end");
    fixture.commit("agent change");
    fixture.git(&["checkout", "-q", "main"]);
    write("main start", "main end");
    fixture.commit("main change");
    fixture.try_git(&["merge", "-q", "agent"]);
}

pub fn resolve_a_merge(app: Rc<App>) -> Finished {
    Box::pin(async move {
        start_merge(&app);
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("Conflict 1 of 2").await;
        window.wait_for("Ours main").await;
        window.wait_for("Theirs agent").await;
        assert!(window.shows("main start") && window.shows("agent start"));
        window.click("Take both").await;
        window.wait_for("1 of 2 left").await;
        window.click("Edit").await;
        window.wait_for("Lines to keep").await;
        window.type_text("written by hand ").await;
        window.click("Cancel").await;
        window.wait_for("1 of 2 left").await;
        window.click("Take theirs").await;
        window.wait_for("All resolved").await;
        assert!(app.fixture.read("page.txt").contains("<<<<<<<"));
        window.click(SAVE).await;
        window.wait_for("Continue").await;
        until("the file is resolved", || {
            app.fixture
                .git(&["diff", "--name-only", "--diff-filter=U"])
                .is_empty()
        })
        .await;
        let page = app.fixture.read("page.txt");
        assert!(page.starts_with("main start\nagent start\nline 1\n"));
        assert!(page.ends_with("line 20\nagent end\n"));
        until("the window shows no conflict", || {
            window.component().get_operation_conflicts() == 0
        })
        .await;
        window.click("Continue").await;
        until("the merge is finished", || {
            app.fixture.git(&["log", "-1", "--format=%P"]).contains(' ')
        })
        .await;
    })
}

pub fn choices_stay(app: Rc<App>) -> Finished {
    Box::pin(async move {
        start_merge(&app);
        app.fixture.write("other.txt", "new\n");
        let window = app.open().await;
        window.resize(900.0, 700.0).await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("Conflict 1 of 2").await;
        assert_buttons_fit(&window, WorkspaceTab::Changes);
        window.click("Take theirs").await;
        window.wait_for("1 of 2 left").await;
        window.click("other.txt").await;
        window.wait_until_gone("Conflict 1 of 2").await;
        window.click("page.txt").await;
        window.wait_for("1 of 2 left").await;
        let page = app.fixture.read("page.txt");
        app.fixture
            .write("page.txt", &page.replace("line 10\n", "line ten\n"));
        window.wait_for("Show 14 unchanged lines").await;
        window.click("Show 14 unchanged lines").await;
        window.wait_for("line ten").await;
        window.wait_for("1 of 2 left").await;
        window.click("Change").await;
        window.wait_for("2 of 2 left").await;
    })
}

pub fn choices_survive_a_restart(app: Rc<App>) -> Finished {
    Box::pin(async move {
        start_merge(&app);
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("Conflict 1 of 2").await;
        window.click("Take theirs").await;
        window.wait_for("1 of 2 left").await;
        drop(window);
        let window = app.restart().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("1 of 2 left").await;
        window.wait_for("Resolved with theirs").await;
        app.fixture.git(&["merge", "--abort"]);
        window.wait_until_gone("1 of 2 left").await;
        app.fixture.try_git(&["merge", "-q", "agent"]);
        window.wait_for("2 of 2 left").await;
    })
}

pub fn deleted_on_one_side(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.git(&["checkout", "-q", "-b", "agent"]);
        fixture.git(&["rm", "-q", "notes.txt"]);
        fixture.commit("removed notes");
        fixture.git(&["checkout", "-q", "main"]);
        fixture.edit_notes();
        fixture.commit("edited notes");
        fixture.try_git(&["merge", "-q", "agent"]);
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("Only ours has this file").await;
        window.click("Delete the file").await;
        window.click("Delete file").await;
        until("the file is deleted", || {
            !app.fixture.repository().join("notes.txt").exists()
        })
        .await;
        window.wait_until_gone("Only ours has this file").await;
    })
}
