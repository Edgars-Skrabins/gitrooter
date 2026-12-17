use std::cell::RefCell;
use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gitrooter_git::GitCli;
use gitrooter_github::{GitHubAuth, GitHubConfig, KeyringTokenStore};
use gitrooter_store::{
    CorruptFile, RepositoryEntry, RepositoryRegistry, Settings, StorePaths, WindowStates,
};
use slint::{CloseRequestResponse, Timer};
use tokio::runtime::Handle;
use uuid::Uuid;

use crate::ThemeMode;
use crate::theme::theme_mode;
use crate::window_geometry::{
    record_geometry, restore_geometry, restore_maximized, track_geometry,
};
use crate::window_registry::WindowRegistry;
use crate::window_state_store::WindowStateStore;
use crate::windows::launcher::LauncherController;
use crate::windows::repository::RepositoryController;
use crate::windows::{WindowController, focus_window};

type Windows = WindowRegistry<Rc<LauncherController>, Rc<RepositoryController>>;

pub struct AppContext {
    runtime: Handle,
    git: GitCli,
    paths: StorePaths,
    settings: RefCell<Settings>,
    registry: Arc<Mutex<RepositoryRegistry>>,
    window_states: WindowStateStore,
    github: Arc<GitHubAuth>,
    recoveries: Vec<CorruptFile>,
    windows: RefCell<Windows>,
}

impl AppContext {
    pub fn load(paths: StorePaths, runtime: Handle) -> anyhow::Result<Rc<Self>> {
        let settings = Settings::load(&paths)?;
        let registry = RepositoryRegistry::load(&paths)?;
        let window_states = WindowStates::load(&paths)?;
        let recoveries: Vec<CorruptFile> = [
            settings.recovered.clone(),
            registry.recovered.clone(),
            window_states.recovered.clone(),
        ]
        .into_iter()
        .flatten()
        .collect();
        for recovered in &recoveries {
            tracing::warn!(
                path = %recovered.path.display(),
                backup = %recovered.backup.display(),
                "replaced a corrupt store file with defaults"
            );
        }
        let git = locate_git(&settings.value)?;
        let github = GitHubAuth::new(GitHubConfig::default(), Box::new(KeyringTokenStore::new()));
        Ok(Rc::new(Self {
            window_states: WindowStateStore::new(
                window_states.value,
                paths.clone(),
                runtime.clone(),
            ),
            runtime,
            git,
            paths,
            settings: RefCell::new(settings.value),
            registry: Arc::new(Mutex::new(registry.value)),
            github: Arc::new(github),
            recoveries,
            windows: RefCell::new(Windows::default()),
        }))
    }

    pub fn runtime(&self) -> &Handle {
        &self.runtime
    }

    pub fn git(&self) -> &GitCli {
        &self.git
    }

    pub fn paths(&self) -> &StorePaths {
        &self.paths
    }

    pub fn settings(&self) -> Settings {
        self.settings.borrow().clone()
    }

    pub fn update_settings(&self, change: impl FnOnce(&mut Settings)) -> anyhow::Result<()> {
        let mut settings = self.settings();
        change(&mut settings);
        settings.save(&self.paths)?;
        *self.settings.borrow_mut() = settings;
        self.apply_theme();
        Ok(())
    }

    pub fn theme_mode(&self) -> ThemeMode {
        theme_mode(self.settings.borrow().theme)
    }

    pub fn registry(&self) -> &Arc<Mutex<RepositoryRegistry>> {
        &self.registry
    }

    pub fn window_states(&self) -> &WindowStateStore {
        &self.window_states
    }

    pub fn github(&self) -> &Arc<GitHubAuth> {
        &self.github
    }

    pub fn recoveries(&self) -> &[CorruptFile] {
        &self.recoveries
    }

    pub fn open_launcher(self: &Rc<Self>) -> anyhow::Result<()> {
        let existing = self.windows.borrow().launcher().cloned();
        if let Some(launcher) = existing {
            return focus_window(launcher.window());
        }
        let launcher = LauncherController::new(self)?;
        let context = Rc::downgrade(self);
        launcher.window().on_close_requested(move || {
            after_close(&context, |context| context.launcher_closed());
            CloseRequestResponse::HideWindow
        });
        launcher.window().show()?;
        self.windows.borrow_mut().set_launcher(launcher);
        Ok(())
    }

    pub fn open_repository(self: &Rc<Self>, path: &Path) -> anyhow::Result<()> {
        let entry = self.register_opened(path)?;
        self.open_repository_entry(entry)
    }

    pub fn open_repository_entry(self: &Rc<Self>, entry: RepositoryEntry) -> anyhow::Result<()> {
        let id = entry.id;
        let existing = self.windows.borrow().repository(id).cloned();
        if let Some(repository) = existing {
            return focus_window(repository.window());
        }
        let repository = RepositoryController::new(self, entry)?;
        let state = self.window_states.get(id);
        restore_geometry(repository.window(), &state);
        let context = Rc::downgrade(self);
        repository.window().on_close_requested(move || {
            after_close(&context, move |context| context.repository_closed(id));
            CloseRequestResponse::HideWindow
        });
        repository.window().show()?;
        restore_maximized(repository.window(), &state);
        let context = Rc::downgrade(self);
        track_geometry(repository.component(), move |geometry| {
            if let Some(context) = context.upgrade() {
                context
                    .window_states
                    .update(id, |state| record_geometry(state, geometry));
            }
        });
        self.windows.borrow_mut().insert_repository(id, repository);
        Ok(())
    }

    pub fn shutdown(&self) {
        self.window_states.flush();
        let windows = self.windows.borrow_mut().clear();
        drop(windows);
    }

    fn register_opened(&self, path: &Path) -> anyhow::Result<RepositoryEntry> {
        let mut registry = self.registry.lock().unwrap_or_else(PoisonError::into_inner);
        let added = registry.add(path, None)?;
        let id = added.entry().id;
        registry.touch_opened(id)?;
        Ok(registry
            .get(id)
            .cloned()
            .unwrap_or_else(|| added.entry().clone()))
    }

    fn apply_theme(&self) {
        let mode = self.theme_mode();
        let (launcher, repositories) = {
            let windows = self.windows.borrow();
            let repositories: Vec<_> = windows
                .repositories()
                .map(|(_, repository)| Rc::clone(repository))
                .collect();
            (windows.launcher().cloned(), repositories)
        };
        if let Some(launcher) = launcher {
            launcher.apply_theme(mode);
        }
        for repository in repositories {
            repository.apply_theme(mode);
        }
    }

    fn launcher_closed(&self) {
        let launcher = self.windows.borrow_mut().take_launcher();
        drop(launcher);
        self.quit_if_no_windows();
    }

    fn repository_closed(&self, id: Uuid) {
        let repository = self.windows.borrow_mut().remove_repository(id);
        drop(repository);
        self.quit_if_no_windows();
    }

    fn quit_if_no_windows(&self) {
        if !self.windows.borrow().is_empty() {
            return;
        }
        if let Err(error) = slint::quit_event_loop() {
            tracing::warn!(%error, "could not quit the event loop");
        }
    }
}

fn after_close(context: &Weak<AppContext>, closed: impl FnOnce(&AppContext) + 'static) {
    let context = context.clone();
    Timer::single_shot(Duration::ZERO, move || {
        if let Some(context) = context.upgrade() {
            closed(&context);
        }
    });
}

fn locate_git(settings: &Settings) -> anyhow::Result<GitCli> {
    let cli = match &settings.git_executable {
        Some(executable) => GitCli::from_executable(executable).or_else(|error| {
            tracing::warn!(%error, executable = %executable.display(), "configured git is unusable");
            GitCli::locate()
        })?,
        None => GitCli::locate()?,
    };
    Ok(cli.with_askpass(std::env::current_exe()?))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;
    use tokio::runtime::{Builder, Runtime};

    use super::*;

    fn runtime() -> Runtime {
        Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap()
    }

    fn paths(dir: &TempDir) -> StorePaths {
        StorePaths::new(dir.path().join("config"), dir.path().join("data"))
    }

    #[test]
    fn loading_a_fresh_store_uses_defaults() {
        let dir = TempDir::new().unwrap();
        let runtime = runtime();
        let context = AppContext::load(paths(&dir), runtime.handle().clone()).unwrap();
        assert!(context.recoveries().is_empty());
        assert_eq!(context.settings(), Settings::default());
        assert_eq!(context.theme_mode(), ThemeMode::System);
        assert!(context.registry().lock().unwrap().list().is_empty());
        assert_eq!(
            context.git().askpass(),
            Some(std::env::current_exe().unwrap().as_path())
        );
    }

    #[test]
    fn corrupt_store_files_are_reported() {
        let dir = TempDir::new().unwrap();
        let paths = paths(&dir);
        fs::create_dir_all(paths.config_dir()).unwrap();
        fs::create_dir_all(paths.data_dir()).unwrap();
        fs::write(paths.settings_file(), "{ broken").unwrap();
        fs::write(paths.window_state_file(), "[]").unwrap();
        let runtime = runtime();
        let context = AppContext::load(paths.clone(), runtime.handle().clone()).unwrap();
        let recovered: Vec<_> = context
            .recoveries()
            .iter()
            .map(|file| file.path.clone())
            .collect();
        assert_eq!(
            recovered,
            vec![paths.settings_file(), paths.window_state_file()]
        );
    }

    #[test]
    fn settings_updates_are_saved() {
        let dir = TempDir::new().unwrap();
        let paths = paths(&dir);
        let runtime = runtime();
        let context = AppContext::load(paths.clone(), runtime.handle().clone()).unwrap();
        context
            .update_settings(|settings| settings.theme = gitrooter_store::ThemePreference::Dark)
            .unwrap();
        assert_eq!(context.theme_mode(), ThemeMode::Dark);
        let saved = Settings::load(&paths).unwrap().value;
        assert_eq!(saved.theme, gitrooter_store::ThemePreference::Dark);
    }

    #[test]
    fn opening_registers_the_repository_and_marks_it_opened() {
        let dir = TempDir::new().unwrap();
        let repository = dir.path().join("repo");
        fs::create_dir_all(repository.join(".git")).unwrap();
        let runtime = runtime();
        let context = AppContext::load(paths(&dir), runtime.handle().clone()).unwrap();
        let first = context.register_opened(&repository).unwrap();
        let second = context.register_opened(&repository).unwrap();
        assert_eq!(first.id, second.id);
        assert!(second.last_opened.is_some());
        assert_eq!(context.registry().lock().unwrap().list().len(), 1);
    }
}
