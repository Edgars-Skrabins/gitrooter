use std::fs;
use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::windows::WindowController;
use gitrooter_app::windows::launcher::LauncherController;
use i_slint_backend_testing::ElementHandle;
use slint::LogicalSize;
use slint::platform::PointerEventButton;
use wiremock::MockServer;

use crate::driver::{App, settle, until};
use crate::github::serve_release;

type Finished = Pin<Box<dyn Future<Output = ()>>>;

pub fn restored_folder(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let folder = app.fixture.repository();
        let moved = folder.with_extension("moved");
        let context = app.load();
        let added = context.registry().lock().unwrap().add(&folder).unwrap();
        fs::rename(&folder, &moved).unwrap();
        context.open_launcher().unwrap();
        let launcher = context.launcher().unwrap();
        launcher.window().set_size(LogicalSize::new(1100.0, 720.0));
        until("the folder is reported missing", || {
            ElementHandle::find_by_accessible_label(launcher.component(), "Locate…")
                .next()
                .is_some()
        })
        .await;
        fs::rename(&moved, &folder).unwrap();
        launcher
            .component()
            .invoke_open_repository(added.entry().id.to_string().into());
        until("the repository opens", || {
            !context.repository_windows().is_empty()
        })
        .await;
    })
}

pub fn untrusted_programs(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let fixture = &app.fixture;
        fixture.write("monitor.sh", "echo ran >> ran.txt\n");
        fixture.git(&["config", "core.fsmonitor", "sh ./monitor.sh"]);
        let ran = fixture.repository().join("ran.txt");
        let context = app.load();
        let open = || context.open_repository(&fixture.repository()).unwrap();
        open();
        until("the launcher opens", || context.launcher().is_some()).await;
        let launcher = context.launcher().unwrap();
        launcher.window().set_size(LogicalSize::new(1100.0, 720.0));
        click(&launcher, "Cancel").await;
        assert!(context.repository_windows().is_empty());
        assert!(context.registry().lock().unwrap().list().is_empty());
        open();
        until("the question comes back", || {
            launcher.component().get_trust_open()
        })
        .await;
        assert!(!ran.exists());
        click(&launcher, "Trust and open").await;
        until("the repository opens", || {
            !context.repository_windows().is_empty()
        })
        .await;
        app.shutdown();
        app.open().await;
        fixture.git(&["config", "core.fsmonitor", "sh ./other.sh"]);
        app.shutdown();
        let context = app.load();
        context.open_repository(&fixture.repository()).unwrap();
        until("a changed program is asked about", || {
            context
                .launcher()
                .is_some_and(|launcher| launcher.component().get_trust_open())
        })
        .await;
    })
}

fn find(launcher: &LauncherController, label: &str) -> Option<ElementHandle> {
    ElementHandle::find_by_accessible_label(launcher.component(), label).next()
}

pub async fn click(launcher: &LauncherController, label: &str) {
    until(label, || find(launcher, label).is_some()).await;
    find(launcher, label)
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    settle().await;
}

pub fn token_sign_in(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let context = app.load();
        context.open_launcher().unwrap();
        let launcher = context.launcher().unwrap();
        launcher.window().set_size(LogicalSize::new(1100.0, 720.0));
        launcher.component().invoke_show_sign_in();
        until("the token field appears", || {
            find(&launcher, "Personal access token").is_some()
        })
        .await;
        let enabled = || find(&launcher, "Sign in").unwrap().accessible_enabled();
        assert_eq!(enabled(), Some(false));
        let field = find(&launcher, "Personal access token").unwrap();
        field.set_accessible_value("ghp_example");
        settle().await;
        assert_eq!(enabled(), Some(true));
        assert_eq!(field.accessible_value().as_deref(), Some(""));
        click(&launcher, "Cancel").await;
        assert!(!launcher.component().get_sign_in_open());
        launcher.component().invoke_show_sign_in();
        settle().await;
        assert_eq!(enabled(), Some(false));
    })
}

pub fn clone_protocol(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let context = app.load();
        context.open_launcher().unwrap();
        let launcher = context.launcher().unwrap();
        launcher.window().set_size(LogicalSize::new(1100.0, 720.0));
        let window = launcher.component();
        window.invoke_show_clone("https://github.com/octocat/hello".into());
        click(&launcher, "SSH").await;
        assert_eq!(window.get_clone_url(), "git@github.com:octocat/hello.git");
        assert!(context.settings().clone_with_ssh);
        click(&launcher, "HTTPS").await;
        assert_eq!(
            window.get_clone_url(),
            "https://github.com/octocat/hello.git"
        );
        window.invoke_show_clone("https://example.com/octocat/hello.git".into());
        settle().await;
        assert!(find(&launcher, "SSH").is_none());
    })
}

pub fn newer_version(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let server = app.wait_on(MockServer::start());
        app.wait_on(serve_release(&server, "v999.0.0"));
        app.use_github(server.uri(), None);
        let repository = app.open().await;
        let context = repository.controller.workspace().context().unwrap();
        context.check_for_updates();
        repository.wait_for("GitRooter 999.0.0 is available").await;
        repository.click("Update…").await;
        let launcher = context.launcher().unwrap();
        launcher.window().set_size(LogicalSize::new(1100.0, 720.0));
        until("the update dialog opens", || {
            find(&launcher, "Update to 999.0.0").is_some() && find(&launcher, "Later").is_some()
        })
        .await;
        assert_eq!(
            find(&launcher, "Update now").is_some(),
            cfg!(all(windows, target_arch = "x86_64"))
        );
        click(&launcher, "Later").await;
        assert!(!launcher.component().get_update_open());
        launcher.component().invoke_open_settings();
        launcher.component().set_settings_tab(1);
        settle().await;
        assert!(find(&launcher, "Check for updates").is_none());
        app.wait_on(server.reset());
        app.wait_on(serve_release(&server, "v0.0.1"));
        context.check_for_updates();
        click(&launcher, "Check for updates").await;
    })
}

pub fn plain_folder(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let folder = app.fixture.repository().with_file_name("plain");
        fs::create_dir(&folder).unwrap();
        let context = app.load();
        context.open_repository(&folder).unwrap();
        until("the launcher explains it", || {
            context
                .launcher()
                .is_some_and(|launcher| find(&launcher, "Not a Git repository").is_some())
        })
        .await;
    })
}
