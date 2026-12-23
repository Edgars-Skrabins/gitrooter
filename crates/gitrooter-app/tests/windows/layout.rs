use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::{HistoryViewState, Theme, WorkspaceTab};
use gitrooter_store::{MAX_FONT_SIZE, MIN_FONT_SIZE};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::platform::Key;
use slint::{ComponentHandle, Model};

use crate::driver::{App, Window, settle};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

pub fn assert_buttons_fit(window: &Window, tab: WorkspaceTab) {
    let limit = window.width();
    for element in window.elements() {
        if !matches!(
            element.accessible_role(),
            Some(AccessibleRole::Button | AccessibleRole::Tab)
        ) {
            continue;
        }
        let right = element.absolute_position().x + element.size().width;
        assert!(
            right <= limit,
            "{:?} ends at {right} of {limit} in {tab:?}",
            element.accessible_label()
        );
    }
}

pub fn buttons_fit(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        app.fixture.add_worktree();
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        window.click("second commit").await;
        window.wait_for("Diff options").await;
        assert_buttons_fit(&window, WorkspaceTab::History);
        window.click("List options").await;
        window.click("Details on the right").await;
        assert_buttons_fit(&window, WorkspaceTab::History);
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("Stage hunk").await;
        assert_buttons_fit(&window, WorkspaceTab::Changes);
        window.show(WorkspaceTab::Worktrees).await;
        window.wait_for("Worktree actions").await;
        assert_buttons_fit(&window, WorkspaceTab::Worktrees);
    })
}

pub fn many_worktrees(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.add_worktrees(8);
        let window = app.open().await;
        window.show(WorkspaceTab::Worktrees).await;
        window.wait_for("agent-8").await;
        let row = window.elements().into_iter().rfind(|element| {
            element.accessible_role() == Some(AccessibleRole::ListItem)
                && element
                    .accessible_label()
                    .is_some_and(|label| label == "agent-8")
        });
        let row = row.unwrap();
        let bottom = row.absolute_position().y + row.size().height;
        assert!(bottom <= window.height(), "the last row ends at {bottom}");
        window
            .hover(row.absolute_position().x + 60.0, bottom - 20.0)
            .await;
        let path = app.fixture.repository().with_file_name("agent-8");
        window.wait_for(&path.display().to_string()).await;
    })
}

pub fn diff_options(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("Diff options").await;
        assert!(!window.shows("Ignore whitespace"));
        window.click("Diff options").await;
        window.wait_for("Ignore whitespace").await;
        window.press(Key::Escape).await;
        window.wait_until_gone("Ignore whitespace").await;
    })
}

pub fn broken_repository(app: Rc<App>) -> Finished {
    Box::pin(async move {
        const NOTICE: &str = "Could not refresh the repository";
        let window = app.open().await;
        window.show(WorkspaceTab::Branches).await;
        window.wait_for("feature").await;
        let config = app.fixture.repository().join(".git").join("config");
        let working = std::fs::read(&config).unwrap();
        std::fs::write(&config, "[broken").unwrap();
        app.fixture.write("notes.txt", "changed\n");
        window.wait_for(NOTICE).await;
        std::fs::write(&config, working).unwrap();
        app.fixture.write("notes.txt", "changed again\n");
        window.wait_until_gone(NOTICE).await;
    })
}

pub fn narrow_window(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.stash_notes();
        app.fixture.edit_notes();
        app.fixture.add_worktree();
        let window = app.open().await;
        window.resize(900.0, 480.0).await;
        for size in [MIN_FONT_SIZE, MAX_FONT_SIZE] {
            app.context()
                .update_settings(window.controller.toasts(), |settings| {
                    settings.font_size = size
                });
            for tab in [
                WorkspaceTab::History,
                WorkspaceTab::Changes,
                WorkspaceTab::Worktrees,
                WorkspaceTab::PullRequests,
                WorkspaceTab::Branches,
                WorkspaceTab::Stashes,
            ] {
                window.show(tab).await;
                assert_buttons_fit(&window, tab);
            }
            window.show(WorkspaceTab::Changes).await;
            let commit = window.find("Commit and push").unwrap();
            assert!(
                bottom(&commit) <= window.height(),
                "{size}: {}",
                bottom(&commit)
            );
        }
    })
}

pub fn text_size(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.add_commits(60);
        let window = app.open().await;
        window.show(WorkspaceTab::History).await;
        window.wait_for("change 60").await;
        let component = window.component();
        let history = component.global::<HistoryViewState>();
        let theme = component.global::<Theme>();
        let resize = |size| {
            app.context()
                .update_settings(window.controller.toasts(), |settings| {
                    settings.font_size = size
                });
        };
        assert_eq!(theme.get_font_size_md(), 14.0);
        history.set_scroll_y(-10.0 * history.get_row_height());
        settle().await;
        let graph = |history: &HistoryViewState| {
            let paths = history.get_rows().row_data(12).unwrap().paths;
            paths.row_data(0).unwrap().commands
        };
        let drawn = graph(&history);
        let mut before = 0.0;
        for size in MIN_FONT_SIZE..=MAX_FONT_SIZE {
            resize(size);
            settle().await;
            assert_eq!(theme.get_font_size_md(), size as f32);
            let row = history.get_row_height();
            assert!(row > before);
            assert!(theme.get_diff_row_height() > theme.get_font_size_sm() * 1.4);
            assert!((history.get_scroll_y() + 10.0 * row).abs() < 1.0);
            before = row;
        }
        assert_ne!(graph(&history), drawn);
    })
}

fn group(window: &Window, label: &str) -> ElementHandle {
    window
        .elements()
        .into_iter()
        .find(|element| {
            element.accessible_role() == Some(AccessibleRole::Groupbox)
                && element.accessible_label().is_some_and(|name| name == label)
        })
        .unwrap_or_else(|| panic!("no group {label:?}; shown: {:#?}", window.labels()))
}

fn bottom(element: &ElementHandle) -> f32 {
    element.absolute_position().y + element.size().height
}

pub fn conflicts_in_a_small_window(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        let files = ["one.txt", "two.txt", "three.txt", "four.txt"];
        let change = |text: &str| {
            for file in files {
                fixture.write(file, text);
            }
            fixture.commit(text.trim());
        };
        change("base\n");
        fixture.git(&["checkout", "-q", "-b", "agent"]);
        change("agent\n");
        fixture.git(&["checkout", "-q", "main"]);
        change("main\n");
        fixture.try_git(&["merge", "-q", "agent"]);
        let window = app.open().await;
        window.show(WorkspaceTab::Changes).await;
        window.wait_for("one.txt").await;
        for height in [640.0, 480.0] {
            window.resize(900.0, height).await;
            assert_buttons_fit(&window, WorkspaceTab::Changes);
            let banner = group(&window, "Merge in progress");
            let commit = group(&window, "Commit");
            assert!(bottom(&banner) <= window.height());
            assert!(
                bottom(&commit) <= banner.absolute_position().y,
                "the commit box ends at {} and the banner starts at {} of {height}",
                bottom(&commit),
                banner.absolute_position().y
            );
            assert!(bottom(&window.find("Commit and push").unwrap()) <= bottom(&commit));
            let position = group(&window, "Conflicts").absolute_position();
            assert!(position.y + 60.0 < commit.absolute_position().y);
            for _ in 0..20 {
                window
                    .scroll(position.x + 40.0, position.y + 40.0, -200.0)
                    .await;
            }
            let staged = group(&window, "Staged");
            assert!(
                bottom(&staged) <= commit.absolute_position().y + 1.0,
                "the staged files end at {} below {}",
                bottom(&staged),
                commit.absolute_position().y
            );
            window
                .scroll(position.x + 40.0, position.y + 40.0, 4000.0)
                .await;
        }
    })
}

pub fn broken_worktree(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.add_worktrees(2);
        app.fixture.write(".git/worktrees/agent-1/HEAD", "");
        let window = app.open().await;
        window.show(WorkspaceTab::Worktrees).await;
        window.wait_for("agent-2").await;
        assert!(window.elements().iter().any(|element| {
            element.accessible_label().as_deref() == Some("agent-1")
                && element
                    .accessible_description()
                    .is_some_and(|text| text.contains("HEAD cannot be read"))
        }));
    })
}

pub fn long_question(app: Rc<App>) -> Finished {
    Box::pin(async move {
        const COUNT: usize = 34;
        app.fixture.add_worktrees(COUNT);
        let agent = |number: usize| {
            app.fixture
                .repository()
                .with_file_name(format!("agent-{number}"))
        };
        app.fixture
            .git(&["-C", "../agent-7", "checkout", "-q", "--detach"]);
        for number in 1..=COUNT {
            std::fs::remove_dir_all(agent(number)).unwrap();
        }
        let window = app.open().await;
        window.show(WorkspaceTab::Worktrees).await;
        for (width, height) in [(1100.0, 720.0), (900.0, 480.0)] {
            window.resize(width, height).await;
            window.click("Prune stale worktrees").await;
            window.wait_for("Prune 34 stale worktrees?").await;
            assert!(
                window
                    .component()
                    .get_confirm_message()
                    .contains("agent-7 at commit")
            );
            for button in ["Cancel", "Prune"] {
                let button = window.wait_for(button).await;
                assert!(
                    bottom(&button) <= window.height(),
                    "{:?} ends at {} of {height}",
                    button.accessible_label(),
                    bottom(&button)
                );
                assert!(button.size().height > 20.0);
            }
            settle().await;
            let message = window.component().get_confirm_message();
            let top = window.wait_for(&message).await.absolute_position().y;
            window.press(Key::PageDown).await;
            let scrolled = window.wait_for(&message).await.absolute_position().y;
            assert!(
                height > 700.0 || scrolled < top,
                "{scrolled} is not above {top}"
            );
            window.press(Key::Escape).await;
            window.wait_until_gone("Prune 34 stale worktrees?").await;
        }
    })
}
