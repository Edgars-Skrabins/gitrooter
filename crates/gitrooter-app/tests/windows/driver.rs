use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gitrooter_app::windows::WindowController;
use gitrooter_app::windows::repository::RepositoryController;
use gitrooter_app::{AppContext, WorkspaceTab};
use gitrooter_github::GitHubAuth;
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{LogicalPosition, LogicalSize, SharedString};
use tokio::runtime::{Builder, Runtime};

use crate::fixture::Fixture;
use crate::github::auth;

const NOWHERE: &str = "http://127.0.0.1:9";
const PATIENCE: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(10);
const SETTLE: Duration = Duration::from_millis(150);
const DEFAULT_SIZE: LogicalSize = LogicalSize::new(1100.0, 720.0);

pub struct App {
    pub fixture: Fixture,
    runtime: Runtime,
    context: RefCell<Option<Rc<AppContext>>>,
    github: RefCell<Option<GitHubAuth>>,
}

impl App {
    pub fn new() -> Rc<App> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .unwrap();
        Rc::new(App {
            fixture: Fixture::new(),
            runtime,
            context: RefCell::new(None),
            github: RefCell::new(None),
        })
    }

    pub fn use_github(&self, api_base: String, token: Option<&str>) {
        *self.github.borrow_mut() = Some(auth(api_base, token));
    }

    pub fn wait_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.runtime.block_on(future)
    }

    pub fn load(&self) -> Rc<AppContext> {
        let (store, runtime) = (self.fixture.store(), self.runtime.handle().clone());
        let github = self
            .github
            .borrow_mut()
            .take()
            .unwrap_or_else(|| auth(NOWHERE.to_owned(), None));
        let context = AppContext::load_with_github(store, runtime, github).unwrap();
        *self.context.borrow_mut() = Some(Rc::clone(&context));
        context
    }

    pub fn context(&self) -> Rc<AppContext> {
        self.context.borrow().clone().unwrap()
    }

    pub async fn open(&self) -> Window {
        let context = self.load();
        context.open_repository(&self.fixture.repository()).unwrap();
        until("the repository window opens", || {
            !context.repository_windows().is_empty()
        })
        .await;
        let controller = context.repository_windows().remove(0);
        let window = Window { controller };
        window.resize(DEFAULT_SIZE.width, DEFAULT_SIZE.height).await;
        until("the repository is loaded", || {
            window.controller.workspace().snapshot().status.is_some()
                && window.controller.workspace().snapshot().worktrees.is_some()
                && window.controller.workspace().snapshot().stashes.is_some()
        })
        .await;
        settle().await;
        window
    }

    pub async fn restart(&self) -> Window {
        self.shutdown();
        self.open().await
    }

    pub fn shutdown(&self) {
        if let Some(context) = self.context.borrow_mut().take() {
            context.shutdown();
        }
    }
}

pub struct Window {
    pub controller: Rc<RepositoryController>,
}

impl Window {
    pub fn component(&self) -> &gitrooter_app::RepositoryWindow {
        self.controller.component()
    }

    pub async fn resize(&self, width: f32, height: f32) {
        self.controller
            .window()
            .set_size(LogicalSize::new(width, height));
        settle().await;
    }

    pub fn width(&self) -> f32 {
        let window = self.controller.window();
        window.size().to_logical(window.scale_factor()).width
    }

    pub fn height(&self) -> f32 {
        let window = self.controller.window();
        window.size().to_logical(window.scale_factor()).height
    }

    pub fn tab(&self) -> WorkspaceTab {
        self.component().get_selected_tab()
    }

    pub fn elements(&self) -> Vec<ElementHandle> {
        let mut elements = Vec::new();
        for role in [
            AccessibleRole::Button,
            AccessibleRole::Tab,
            AccessibleRole::ListItem,
            AccessibleRole::Text,
            AccessibleRole::TextInput,
            AccessibleRole::Checkbox,
            AccessibleRole::Switch,
            AccessibleRole::Groupbox,
        ] {
            elements.extend(
                i_slint_backend_testing::ElementQuery::from_root(self.component())
                    .match_descendants()
                    .match_accessible_role(role)
                    .find_all(),
            );
        }
        elements
    }

    pub fn labels(&self) -> Vec<String> {
        self.elements()
            .iter()
            .filter_map(|element| element.accessible_label())
            .map(String::from)
            .collect()
    }

    pub fn find(&self, label: &str) -> Option<ElementHandle> {
        ElementHandle::find_by_accessible_label(self.component(), label).next()
    }

    pub fn shows(&self, label: &str) -> bool {
        self.find(label).is_some()
    }

    pub async fn wait_for(&self, label: &str) -> ElementHandle {
        let started = Instant::now();
        loop {
            if let Some(element) = self.find(label) {
                return element;
            }
            assert!(
                started.elapsed() < PATIENCE,
                "{label:?} never appeared; shown: {:#?}",
                self.labels()
            );
            pause(POLL).await;
        }
    }

    pub async fn wait_until_gone(&self, label: &str) {
        until(&format!("{label:?} goes away"), || !self.shows(label)).await;
    }

    pub async fn click(&self, label: &str) {
        let element = self.wait_for(label).await;
        element.mock_single_click(PointerEventButton::Left);
        settle().await;
    }

    pub async fn click_topmost(&self, label: &str) {
        self.wait_for(label).await;
        let element = ElementHandle::find_by_accessible_label(self.component(), label)
            .last()
            .unwrap();
        element.mock_single_click(PointerEventButton::Left);
        settle().await;
    }

    pub async fn open_menu(&self, label: &str) {
        const INSET: f32 = 5.0;
        let position = self.wait_for(label).await.absolute_position();
        let (x, y) = (position.x + INSET, position.y + INSET);
        self.press_at(x, y, PointerEventButton::Right).await;
    }

    pub async fn click_at(&self, x: f32, y: f32) {
        self.press_at(x, y, PointerEventButton::Left).await;
    }

    pub async fn press_at(&self, x: f32, y: f32, button: PointerEventButton) {
        let position = LogicalPosition::new(x, y);
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
        settle().await;
    }

    pub async fn scroll(&self, x: f32, y: f32, distance: f32) {
        self.send(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(x, y),
            delta_x: 0.0,
            delta_y: distance,
        });
        settle().await;
    }

    pub async fn hover(&self, x: f32, y: f32) {
        for step in 0..2 {
            let position = LogicalPosition::new(x + step as f32, y);
            self.send(WindowEvent::PointerMoved { position });
        }
        pause(Duration::from_secs(2)).await;
    }

    pub async fn press(&self, text: impl Into<SharedString>) {
        let text = text.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
        settle().await;
    }

    pub async fn control(&self, key: &str) {
        let control = SharedString::from(Key::Control);
        self.send(WindowEvent::KeyPressed {
            text: control.clone(),
        });
        self.send(WindowEvent::KeyPressed { text: key.into() });
        self.send(WindowEvent::KeyReleased { text: key.into() });
        self.send(WindowEvent::KeyReleased { text: control });
        settle().await;
    }

    pub async fn shift(&self, key: Key) {
        let shift = SharedString::from(Key::Shift);
        self.send(WindowEvent::KeyPressed {
            text: shift.clone(),
        });
        self.press(key).await;
        self.send(WindowEvent::KeyReleased { text: shift });
        settle().await;
    }

    pub async fn type_text(&self, text: &str) {
        for character in text.chars() {
            self.send(WindowEvent::KeyPressed {
                text: character.into(),
            });
            self.send(WindowEvent::KeyReleased {
                text: character.into(),
            });
        }
        settle().await;
    }

    pub async fn show(&self, tab: WorkspaceTab) {
        let key = match tab {
            WorkspaceTab::History => "1",
            WorkspaceTab::Changes => "2",
            WorkspaceTab::Worktrees => "3",
            WorkspaceTab::PullRequests => "4",
            WorkspaceTab::Branches => "5",
            WorkspaceTab::Stashes => "6",
        };
        self.control(key).await;
        assert_eq!(self.tab(), tab);
    }

    fn send(&self, event: WindowEvent) {
        self.controller.window().dispatch_event(event);
    }
}

pub async fn until(what: &str, condition: impl Fn() -> bool) {
    let started = Instant::now();
    while !condition() {
        assert!(started.elapsed() < PATIENCE, "waited too long until {what}");
        pause(POLL).await;
    }
}

pub async fn settle() {
    pause(SETTLE).await;
}

async fn pause(duration: Duration) {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    slint::Timer::single_shot(duration, move || {
        let _ = sender.send(());
    });
    let _ = receiver.await;
}
