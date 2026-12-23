use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::windows::WindowController;
use gitrooter_app::{AppContext, RepositoryTabsState, WorkspaceTab};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model, SharedString};
use uuid::Uuid;

use crate::driver::{App, Window, settle, until};
use crate::launcher;

type Finished = Pin<Box<dyn Future<Output = ()>>>;

fn register(app: &App, context: &AppContext, names: &[&str]) -> Vec<Uuid> {
    let mut registry = context.registry().lock().unwrap();
    names
        .iter()
        .map(|name| {
            let path = app.fixture.other_repository(name);
            registry.add(&path).unwrap().entry().id
        })
        .collect()
}

fn window_of(context: &AppContext, id: Uuid) -> Window {
    let controller = context
        .repository_windows()
        .into_iter()
        .find(|controller| controller.id() == id)
        .unwrap();
    Window { controller }
}

fn is_shown(window: &Window) -> bool {
    window
        .component()
        .global::<RepositoryTabsState>()
        .get_shown()
}

fn tab_names(window: &Window) -> Vec<String> {
    window
        .component()
        .global::<RepositoryTabsState>()
        .get_tabs()
        .iter()
        .map(|tab| tab.name.into())
        .collect()
}

async fn add_beta(app: &App) -> (Window, Window) {
    let first = app.open().await;
    let context = app.context();
    let beta = register(app, &context, &["beta"])[0];
    first.click("Open another repository in a tab").await;
    first.type_text("bet").await;
    first.press(Key::Return).await;
    until("the second repository opens", || {
        context.repository_windows().len() == 2
    })
    .await;
    settle().await;
    let second = window_of(&context, beta);
    (first, second)
}

pub fn adding_and_closing(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let (first, second) = add_beta(&app).await;
        assert!(is_shown(&second) && !is_shown(&first));
        assert_eq!(tab_names(&first), ["repo", "beta"]);
        assert_eq!(tab_names(&second), ["repo", "beta"]);
        second.show(WorkspaceTab::Changes).await;
        second.control(&SharedString::from(Key::Tab)).await;
        assert!(is_shown(&first) && !is_shown(&second));
        assert_eq!(first.tab(), WorkspaceTab::History);
        first.show(WorkspaceTab::Branches).await;
        assert_eq!(second.tab(), WorkspaceTab::Changes);
        first.click("beta").await;
        assert!(is_shown(&second));
        second.control("w").await;
        until("the tab closes", || {
            app.context().repository_windows().len() == 1
        })
        .await;
        settle().await;
        assert!(is_shown(&first));
        assert_eq!(tab_names(&first), ["repo"]);
        app.context().open_launcher().unwrap();
        first.show(WorkspaceTab::Changes).await;
        first.control("w").await;
        until("the window closes", || {
            app.context().repository_windows().is_empty()
        })
        .await;
    })
}

pub fn hidden_tabs(app: Rc<App>) -> Finished {
    Box::pin(async move {
        app.fixture.edit_notes();
        let (first, second) = add_beta(&app).await;
        second.show(WorkspaceTab::Changes).await;
        second.click("Summary (required)").await;
        first.component().invoke_tab_selected(WorkspaceTab::Changes);
        first.component().invoke_stash_requested();
        settle().await;
        second.type_text("kept here").await;
        assert_eq!(
            second
                .wait_for("Summary (required)")
                .await
                .accessible_value(),
            Some("kept here".into())
        );
        assert!(!second.shows("Message"));
        second.click("repo").await;
        first.wait_for("Message").await;
    })
}

pub fn opening_twice(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let (first, second) = add_beta(&app).await;
        let context = app.context();
        context.open_repository(&app.fixture.repository()).unwrap();
        until("the open tab is shown", || is_shown(&first)).await;
        assert!(!is_shown(&second));
        assert_eq!(context.repository_windows().len(), 2);
    })
}

pub fn saving_a_group(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let (first, second) = add_beta(&app).await;
        second.click("More").await;
        second.click("Save tabs as group…").await;
        second.type_text("Work").await;
        second.click("Save group").await;
        second.wait_until_gone("Group name").await;
        let context = app.context();
        until("the group is saved", || {
            let registry = context.registry().lock().unwrap();
            let members: Vec<Uuid> = registry
                .group_members("work")
                .iter()
                .map(|entry| entry.id)
                .collect();
            members == [first.controller.id(), second.controller.id()]
        })
        .await;
    })
}

pub fn opening_a_group(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let context = app.load();
        let ids = register(&app, &context, &["alpha", "beta", "gamma"]);
        context
            .registry()
            .lock()
            .unwrap()
            .save_group("Work", &[ids[0], ids[1], ids[2]])
            .unwrap();
        context.open_launcher().unwrap();
        let window = context.launcher().unwrap();
        window.window().set_size(LogicalSize::new(1100.0, 720.0));
        settle().await;
        launcher::click(&window, "gamma").await;
        let send = |event| window.window().dispatch_event(event);
        let order = || -> Vec<Uuid> {
            let registry = context.registry().lock().unwrap();
            let members = registry.group_members("work");
            members.iter().map(|entry| entry.id).collect()
        };
        send(WindowEvent::KeyPressed {
            text: Key::Alt.into(),
        });
        send(WindowEvent::KeyPressed {
            text: Key::UpArrow.into(),
        });
        send(WindowEvent::KeyReleased {
            text: Key::UpArrow.into(),
        });
        send(WindowEvent::KeyReleased {
            text: Key::Alt.into(),
        });
        until("the keyboard moves it up", || {
            order() == [ids[0], ids[2], ids[1]]
        })
        .await;
        settle().await;
        let row = launcher::find(&window, "alpha").unwrap();
        let start = row.absolute_position();
        let step = row.size().height;
        let at = |rows: f32| LogicalPosition::new(start.x + 40.0, start.y + step * (0.5 + rows));
        let button = PointerEventButton::Left;
        send(WindowEvent::PointerMoved { position: at(0.0) });
        send(WindowEvent::PointerPressed {
            position: at(0.0),
            button,
        });
        for rows in [0.5, 1.0, 2.1] {
            send(WindowEvent::PointerMoved { position: at(rows) });
        }
        send(WindowEvent::PointerReleased {
            position: at(2.1),
            button,
        });
        until("dragging moves it to the end", || {
            order() == [ids[2], ids[1], ids[0]]
        })
        .await;
        settle().await;
        launcher::click(&window, "Open group Work").await;
        until("the group opens", || {
            context.repository_windows().len() == 3
        })
        .await;
        settle().await;
        let first = window_of(&context, ids[2]);
        assert!(is_shown(&first));
        assert_eq!(tab_names(&first), ["gamma", "beta", "alpha"]);
    })
}
