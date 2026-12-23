use std::fs;
use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::windows::WindowController;
use gitrooter_app::windows::launcher::LauncherController;
use gitrooter_store::{AccountAccess, AccountEntry, AccountList};
use slint::LogicalSize;
use wiremock::MockServer;

use crate::driver::{App, settle, until};
use crate::github::serve_account;
use crate::launcher::{click, find};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

const TOKEN_FIELD: &str = "Personal access token";

pub fn add_a_token(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let server = MockServer::start().await;
        serve_account(&server, "ghp_right", "octocat").await;
        app.use_github(server.uri(), None);
        let launcher = open_launcher(&app);
        click(&launcher, "Add GitHub account").await;
        wait_for(&launcher, TOKEN_FIELD).await;
        let enabled = || find(&launcher, "Add account").unwrap().accessible_enabled();
        assert_eq!(enabled(), Some(false));
        type_token(&launcher, "ghp_wrong").await;
        assert_eq!(enabled(), Some(true));
        let field = find(&launcher, TOKEN_FIELD).unwrap();
        assert_eq!(field.accessible_value().as_deref(), Some(""));
        click(&launcher, "Add account").await;
        until("the token is refused", || {
            let error = launcher.settings_state().get_account_error();
            error.starts_with("GitHub did not accept this token")
        })
        .await;
        type_token(&launcher, "ghp_right").await;
        click(&launcher, "Add account").await;
        wait_for(&launcher, "GitHub account octocat").await;
        assert!(!launcher.settings_state().get_account_open());
        let saved = fs::read_to_string(app.fixture.store().accounts_file()).unwrap();
        assert!(saved.contains("octocat") && !saved.contains("ghp_"));
        click(&launcher, "GitHub account octocat").await;
        wait_for(&launcher, "Remove octocat").await;
    })
}

pub fn refused_token(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let server = MockServer::start().await;
        serve_account(&server, "ghp_new", "octocat").await;
        app.use_github(server.uri(), Some("ghp_expired"));
        let launcher = open_launcher(&app);
        click(&launcher, "GitHub").await;
        wait_for(&launcher, "GitHub refused your token").await;
        launcher.settings_state().invoke_show_accounts();
        wait_for(&launcher, "Needs a new token").await;
        click(&launcher, "Replace the token of GitHub account").await;
        wait_for(&launcher, TOKEN_FIELD).await;
        type_token(&launcher, "ghp_new").await;
        click(&launcher, "Add account").await;
        wait_for(&launcher, "Remove octocat").await;
        assert!(find(&launcher, "Needs a new token").is_none());
        assert_eq!(app.context().accounts().list().len(), 1);
        click(&launcher, "Cancel").await;
        assert!(find(&launcher, "GitHub refused your token").is_none());
    })
}

pub fn default_and_removal(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let mut saved = AccountList::load(&app.fixture.store()).unwrap().value;
        for login in ["work", "home"] {
            let key = app.fixture.repository().join(login);
            let access = AccountAccess::Ssh { key };
            saved.add(AccountEntry::new(login, "", access)).unwrap();
        }
        let launcher = open_launcher(&app);
        click(&launcher, "GitHub").await;
        wait_for(&launcher, "Add an access token").await;
        wait_for(&launcher, "GitHub account work").await;
        launcher.settings_state().invoke_show_accounts();
        click(&launcher, "Make home the default").await;
        wait_for(&launcher, "Make work the default").await;
        click(&launcher, "Remove home").await;
        wait_for(&launcher, "Remove home?").await;
        click(&launcher, "Cancel").await;
        assert_eq!(app.context().accounts().list().len(), 2);
        click(&launcher, "Remove home").await;
        click(&launcher, "Remove").await;
        until("the account is removed", || {
            find(&launcher, "Remove home").is_none()
        })
        .await;
        let left = AccountList::load(&app.fixture.store()).unwrap().value;
        assert_eq!(left.list().len(), 1);
        assert_eq!(left.default_account().unwrap().login, "work");
    })
}

fn open_launcher(app: &App) -> Rc<LauncherController> {
    let context = app.load();
    context.open_launcher().unwrap();
    let launcher = context.launcher().unwrap();
    launcher.window().set_size(LogicalSize::new(1100.0, 720.0));
    launcher
}

async fn wait_for(launcher: &LauncherController, label: &str) {
    until(label, || find(launcher, label).is_some()).await;
    settle().await;
}

async fn type_token(launcher: &LauncherController, token: &str) {
    find(launcher, TOKEN_FIELD)
        .unwrap()
        .set_accessible_value(token);
    settle().await;
}
