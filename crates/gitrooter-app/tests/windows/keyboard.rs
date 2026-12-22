use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::{WorkspaceTab, WorktreesViewState};
use i_slint_backend_testing::AccessibleRole;
use slint::platform::Key;
use slint::{ComponentHandle, Model};

use crate::driver::{App, until};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

pub fn after_tabs(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        window.click("second commit").await;
        window.show(WorkspaceTab::Worktrees).await;
        window.click("Filter worktrees").await;
        window.show(WorkspaceTab::History).await;
        window.show(WorkspaceTab::Changes).await;
        window.click("History").await;
        window.show(WorkspaceTab::Changes).await;
    })
}

pub fn after_dialogs(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.add_remote();
        app.fixture.write("new.txt", "new\n");
        app.fixture.commit("third commit");
        let window = app.open().await;
        window.click("Push").await;
        window.wait_for("Force with lease").await;
        window.press(Key::Return).await;
        window.wait_until_gone("Force with lease").await;
        window.show(WorkspaceTab::Worktrees).await;
        window.click("Branch").await;
        window.wait_for("Create branch").await;
        window.press(Key::Escape).await;
        window.show(WorkspaceTab::History).await;
    })
}

pub fn confirmation_focus(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click("notes.txt").await;
        window.press(Key::Delete).await;
        window.wait_for("Discard changes?").await;
        window.press(Key::Return).await;
        window.wait_until_gone("Discard changes?").await;
        assert!(app.fixture.git(&["diff"]).contains("edited here"));
        window.show(WorkspaceTab::History).await;
    })
}

pub fn filter(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        window.control("f").await;
        window.type_text("nowhere").await;
        window.wait_for("Nothing matches “nowhere”").await;
        assert!(window.shows("Worktrees"));
        assert!(!window.shows("Branches"));
    })
}

pub fn sidebar(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.git(&["branch", "aside"]);
        let window = app.open().await;
        window.control("f").await;
        window.press(Key::DownArrow).await;
        window.press(Key::LeftArrow).await;
        window.wait_until_gone("Worktrees").await;
        window.press(Key::RightArrow).await;
        window.wait_for("Worktrees").await;
        window.press(Key::DownArrow).await;
        window.press(Key::DownArrow).await;
        window.press(Key::Return).await;
        assert_eq!(window.tab(), WorkspaceTab::Changes);
        window.control("f").await;
        window.type_text("aside").await;
        window.press(Key::DownArrow).await;
        window.press(Key::End).await;
        window.press(Key::Menu).await;
        window.wait_for("Rename…").await;
        window.press(Key::Escape).await;
        window.wait_until_gone("Rename…").await;
        window.press(Key::Return).await;
        window.wait_for("Current branch aside").await;
    })
}

pub fn worktrees(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.add_worktrees(2);
        let window = app.open().await;
        window.show(WorkspaceTab::Worktrees).await;
        let selected = || {
            window
                .component()
                .global::<WorktreesViewState>()
                .get_selected_id()
        };
        until("a worktree is selected", || !selected().is_empty()).await;
        let first = selected();
        window.press(Key::DownArrow).await;
        let second = selected();
        assert_ne!(first, second);
        window.press(Key::UpArrow).await;
        assert_eq!(selected(), first);
        window.click("Filter worktrees").await;
        window.press(Key::DownArrow).await;
        assert_eq!(selected(), second);
    })
}

pub fn commit_menu(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        window.click("Search message, author or SHA").await;
        window.press(Key::DownArrow).await;
        window.press(Key::DownArrow).await;
        window.press(Key::Menu).await;
        window.wait_for("Copy subject").await;
        for _ in 0..4 {
            window.press(Key::DownArrow).await;
        }
        window.press(Key::Return).await;
        until("the commit is reverted", || {
            app.fixture
                .git(&["log", "-1", "--format=%s"])
                .starts_with("Revert")
        })
        .await;
    })
}

pub fn change_menu(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("notes.txt").await;
        window.press(Key::DownArrow).await;
        window.press(Key::Menu).await;
        window.wait_for("Copy path").await;
    })
}

pub fn dialog_keeps_focus(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        for key in [Key::Tab, Key::Backtab] {
            for presses in 1..10 {
                window.click("Branch").await;
                window.wait_for("Start point").await;
                for _ in 0..presses {
                    window.press(key).await;
                }
                window.press(Key::Escape).await;
                window.wait_until_gone("Start point").await;
            }
        }
    })
}

pub fn base_branch_picker(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.add_worktrees(1);
        let window = app.open().await;
        window.show(WorkspaceTab::Worktrees).await;
        window.click("Choose base branch").await;
        window.wait_for("Base branch").await;
        let base = || {
            window
                .component()
                .global::<WorktreesViewState>()
                .get_base_branch()
        };
        let choices = window
            .component()
            .global::<WorktreesViewState>()
            .get_branch_choices();
        let second = choices.row_data(1).unwrap();
        assert_ne!(base(), second);
        window.press(Key::DownArrow).await;
        window.press(Key::Return).await;
        until("the base branch is changed", || base() == second).await;
        window.wait_until_gone("Base branch").await;
    })
}

pub fn field_names(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        window.click("Branch").await;
        window.wait_for("Start point").await;
        let roles: Vec<_> = window
            .elements()
            .iter()
            .filter(|element| element.accessible_label().as_deref() == Some("Name"))
            .map(|element| element.accessible_role())
            .collect();
        assert!(!roles.is_empty());
        assert!(
            roles
                .iter()
                .all(|role| *role == Some(AccessibleRole::TextInput))
        );
    })
}

pub fn folders_in_changes(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.write("inner/one.txt", "one\n");
        fixture.write("inner/two.txt", "two\n");
        fixture.git(&["add", "-N", "inner"]);
        let staged = || fixture.git(&["diff", "--cached", "--name-only"]);
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("one.txt").await;
        window.click("Show as tree").await;
        window.wait_for("inner").await;
        window.show(WorkspaceTab::History).await;
        window.show(WorkspaceTab::Changes).await;
        window.press(Key::UpArrow).await;
        window.press(Key::LeftArrow).await;
        window.wait_until_gone("two.txt").await;
        window.press(Key::RightArrow).await;
        window.wait_for("two.txt").await;
        window.press(Key::RightArrow).await;
        window.press(Key::DownArrow).await;
        window.press(Key::LeftArrow).await;
        window.press(Key::LeftArrow).await;
        window.wait_until_gone("one.txt").await;
        window.press(" ").await;
        until("the folder is staged", || {
            staged() == "inner/one.txt\ninner/two.txt"
        })
        .await;
        window.wait_for("Unstage file").await;
        window.press(" ").await;
        until("one file is unstaged", || staged().lines().count() == 1).await;
    })
}

pub fn long_conflict(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        let write = |name: &str| {
            let lines: String = (1..=200).map(|line| format!("{name} {line}\n")).collect();
            fixture.write("page.txt", &lines);
            fixture.commit(name);
        };
        write("start");
        fixture.git(&["checkout", "-q", "-b", "agent"]);
        write("theirs");
        fixture.git(&["checkout", "-q", "main"]);
        write("ours");
        fixture.try_git(&["merge", "-q", "agent"]);
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("ours 1").await;
        for _ in 0..40 {
            window.press(Key::Tab).await;
            window.press(Key::PageDown).await;
            if !window.shows("ours 1") {
                break;
            }
        }
        assert!(!window.shows("ours 1"));
        window.press(Key::End).await;
        window.wait_for("theirs 200").await;
        window.press(Key::Home).await;
        window.wait_for("ours 1").await;
        assert!(!window.shows("theirs 200"));
        for _ in 0..40 {
            window.press(Key::DownArrow).await;
        }
        assert!(!window.shows("ours 1"));
    })
}

pub fn menu_out_of_view(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.add_commits(200);
        for number in 100..160 {
            fixture.write(&format!("file-{number}.txt"), "new\n");
            fixture.git(&["branch", &format!("topic-{number}")]);
        }
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        window.press(Key::DownArrow).await;
        window.press(Key::DownArrow).await;
        let away = async |label: &str, distance: f32| {
            let place = window.wait_for(label).await.absolute_position();
            for _ in 0..4 {
                window.scroll(place.x + 5.0, place.y + 5.0, distance).await;
            }
            window.wait_until_gone(label).await;
        };
        away("change 199", -1000.0).await;
        window.press(Key::Menu).await;
        window.wait_for("Copy subject").await;
        window.press(Key::Escape).await;
        window.wait_for("change 199").await;

        window.show(WorkspaceTab::Changes).await;
        window.press(Key::DownArrow).await;
        away("file-102.txt", -1000.0).await;
        window.press(Key::Menu).await;
        window.wait_for("Copy path").await;
        window.press(Key::Escape).await;
        window.wait_for("file-102.txt").await;

        window.control("f").await;
        window.type_text("topic").await;
        window.press(Key::DownArrow).await;
        window.press(Key::End).await;
        away("topic-159", 1000.0).await;
        window.press(Key::Menu).await;
        window.wait_for("Rename…").await;
        window.press(Key::Escape).await;
        window.wait_for("topic-159").await;
    })
}

pub fn leave_a_stash(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.stash_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.click("saved work").await;
        until("the stash is shown", || {
            window.component().get_stash_shown()
        })
        .await;
        window.press(Key::Escape).await;
        assert!(!window.component().get_stash_shown());
        assert_eq!(window.tab(), WorkspaceTab::Changes);
        window.wait_for("No local changes").await;
    })
}

pub fn diff_lines(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.write("notes.txt", "first\nedited here\nthird\none\ntwo\n");
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        let place = window.wait_for("edited here").await.absolute_position();
        window.click_at(place.x + 10.0, place.y + 8.0).await;
        window.wait_for("Copy").await;
        window.press(Key::Escape).await;
        window.wait_until_gone("Copy").await;
        window.press(Key::Return).await;
        window.wait_for("Copy").await;
        for _ in 0..4 {
            window.press(Key::DownArrow).await;
        }
        window.wait_for("Stage 1 line").await;
        window.shift(Key::DownArrow).await;
        window.wait_for("Stage 2 lines").await;
        window.press(Key::Escape).await;
        window.wait_until_gone("Copy").await;
        window.press(Key::Return).await;
        for _ in 0..4 {
            window.press(Key::DownArrow).await;
        }
        window.click("Stage 1 line").await;
        until("one line is staged", || {
            fixture
                .git(&["diff", "--cached", "--numstat"])
                .starts_with("1\t0")
        })
        .await;
        assert!(fixture.git(&["show", ":notes.txt"]).ends_with("one"));
        window.show(WorkspaceTab::History).await;
    })
}
