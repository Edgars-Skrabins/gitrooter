use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::{ChangesViewState, WorkspaceTab};
use slint::ComponentHandle;

use crate::driver::{App, until};
use crate::runner::GLOBAL_CONFIG_VARIABLE;

type Finished = Pin<Box<dyn Future<Output = ()>>>;

pub fn stage_hunk(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click("Stage hunk").await;
        until("the hunk is staged", || {
            app.fixture
                .git(&["diff", "--cached"])
                .contains("edited here")
        })
        .await;
        window.wait_for("Unstage hunk").await;
        assert_eq!(app.fixture.git(&["diff"]), "");
    })
}

pub fn commit(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click("Stage file").await;
        window.wait_for("Unstage file").await;
        window.click("Summary (required)").await;
        window.type_text("written in a test").await;
        window.click("Commit 1 file").await;
        until("the commit exists", || {
            app.fixture.git(&["log", "-1", "--format=%s"]) == "written in a test"
        })
        .await;
        window.wait_for("No local changes").await;
        window.show(WorkspaceTab::History).await;
        window.wait_for("written in a test").await;
    })
}

pub fn commit_without_identity(app: Rc<App>) -> Finished {
    Box::pin(async move {
        const TITLE: &str = "Git needs your name and email";
        let config = PathBuf::from(std::env::var_os(GLOBAL_CONFIG_VARIABLE).unwrap());
        let fixture = &app.fixture;
        fixture.git(&["config", "--unset", "user.name"]);
        fixture.git(&["config", "--unset", "user.email"]);
        fixture.git(&["config", "user.useConfigOnly", "true"]);
        fixture.edit_notes();
        fixture.git(&["add", "-A"]);
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click("Summary (required)").await;
        window.type_text("written in a test").await;
        window.click("Commit 1 file").await;
        window.wait_for(TITLE).await;
        window.click("Cancel").await;
        window.wait_for("Commit was not finished").await;
        assert!(!config.exists());
        window.click("Commit 1 file").await;
        window.wait_for(TITLE).await;
        window.click_topmost("Name").await;
        window.type_text("Robin Reed").await;
        window.click("Save for all repositories").await;
        assert!(!config.exists());
        window.click_topmost("Email").await;
        window.type_text("robin@example.com").await;
        window.click("Save for all repositories").await;
        window.wait_until_gone(TITLE).await;
        window.click("Commit 1 file").await;
        until("the commit exists", || {
            fixture.git(&["log", "-1", "--format=%s %an %ae"])
                == "written in a test Robin Reed robin@example.com"
        })
        .await;
        assert!(std::fs::read_to_string(&config).unwrap().contains("Robin"));
    })
}

pub fn amend(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        let parent = fixture.git(&["rev-parse", "HEAD~1"]);
        fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click("Stage file").await;
        window.wait_for("Unstage file").await;
        window.click("Amend last commit").await;
        window.click_topmost("Amend last commit").await;
        window.wait_for("Amended").await;
        assert_eq!(fixture.git(&["rev-parse", "HEAD~1"]), parent);
        assert_eq!(fixture.git(&["log", "-1", "--format=%s"]), "second commit");
        assert!(
            fixture
                .git(&["show", "HEAD:notes.txt"])
                .contains("edited here")
        );
    })
}

pub fn unsaved_message(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        let ui = window.component().global::<ChangesViewState>();
        window.show(WorkspaceTab::Changes).await;
        window.click("Summary (required)").await;
        window.type_text("half written").await;
        window.click("Description").await;
        window.type_text("more words").await;
        assert_eq!(ui.get_description(), "more words");
        window.click("Amend last commit").await;
        until("the last message is shown", || {
            ui.get_summary() == "second commit"
        })
        .await;
        window.click("Summary (required)").await;
        window.type_text("better ").await;
        let edited = ui.get_summary();
        assert_ne!(edited, "second commit");
        drop(window);

        let window = app.restart().await;
        let ui = window.component().global::<ChangesViewState>();
        window.show(WorkspaceTab::Changes).await;
        until("the amend is resumed", || ui.get_amend()).await;
        assert_eq!(ui.get_summary(), edited);
        window.click("Amend last commit").await;
        assert_eq!(ui.get_summary(), "half written");
        assert_eq!(ui.get_description(), "more words");
        drop(window);

        let window = app.restart().await;
        let ui = window.component().global::<ChangesViewState>();
        assert_eq!(ui.get_summary(), "half written");
        assert!(!ui.get_amend());
    })
}

pub fn discard(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.open_menu("notes.txt").await;
        window.click("Discard changes…").await;
        window.click("Cancel").await;
        assert!(fixture.read("notes.txt").contains("edited here"));
        window.open_menu("notes.txt").await;
        window.click("Discard changes…").await;
        window.click("Discard").await;
        window.wait_for("No local changes").await;
        assert!(!fixture.read("notes.txt").contains("edited here"));
    })
}

pub fn many_untracked_files(app: Rc<App>) -> Finished {
    Box::pin(async move {
        const FILES: usize = 3_000;
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("No local changes").await;
        for number in 0..FILES {
            app.fixture.write(&format!("generated-{number:05}.txt"), "");
        }
        until("every file is counted", || {
            usize::try_from(window.component().get_changed_files()) == Ok(FILES)
        })
        .await;
        window.wait_for("generated-00000.txt").await;
        window.click("Stage all").await;
        until("every file is staged", || {
            app.fixture
                .git(&["diff", "--cached", "--name-only"])
                .lines()
                .count()
                == FILES
        })
        .await;
    })
}

pub fn typing_during_a_commit(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        let committed = || fixture.git(&["log", "-1", "--format=%s"]);
        fixture.write_hook(
            "pre-commit",
            "#!/bin/sh\nwhile [ ! -f .git/typed ]; do sleep 0.1; done\n",
        );
        fixture.edit_notes();
        fixture.git(&["add", "-A"]);
        let window = app.open().await;
        let ui = window.component().global::<ChangesViewState>();
        window.show(WorkspaceTab::Changes).await;
        window.click("Summary (required)").await;
        window.type_text("first message").await;
        window.click("Commit 1 file").await;
        window.click("Summary (required)").await;
        window.type_text(" and more").await;
        assert!(ui.get_committing());
        let typed = ui.get_summary();
        assert_ne!(typed, "first message");
        fixture.write(".git/typed", "");
        until("the commit is finished", || {
            !ui.get_committing() && committed() == "first message"
        })
        .await;
        window.wait_for("No local changes").await;
        assert_eq!(ui.get_summary(), typed);
        fixture.write("notes.txt", "first\nonce more\nthird\n");
        window.click("Stage file").await;
        window.click("Commit 1 file").await;
        until("the second commit is finished", || {
            !ui.get_committing() && committed() == typed.as_str()
        })
        .await;
        until("the message is cleared", || ui.get_summary().is_empty()).await;
    })
}

pub fn discard_a_nested_repository(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.git(&["init", "-q", "inner"]);
        fixture.write("inner/kept.txt", "kept\n");
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click("Discard…").await;
        window.click("Discard").await;
        window.wait_for("Discard changes failed").await;
        assert_eq!(fixture.read("inner/kept.txt"), "kept\n");
    })
}
