mod updating;

use std::cell::RefCell;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use gitrooter_git::{GitCli, Repository, RepositoryPaths};
use gitrooter_github::{GitHubAuth, GitHubConfig, KeyringTokenStore};
use gitrooter_store::{
    AccountList, CorruptFile, RepositoryEntry, RepositoryRegistry, Settings, StorePaths,
    WindowStates,
};
use slint::platform::WindowEvent;
use slint::{CloseRequestResponse, Timer};
use tokio::runtime::Handle;
use uuid::Uuid;

use self::updating::Updates;
use crate::Tone;
use crate::accounts::Accounts;
use crate::requests::OrderedWrites;
use crate::tab_window::TabWindow;
use crate::tasks::{spawn_future_then, spawn_then};
use crate::theme::{ThemeChoice, apply_frame_theme_when_shown};
use crate::window_geometry::{
    WindowChange, capture_geometry, keep_on_screen, record_geometry, restore_geometry,
    restore_maximized, track_window,
};
use crate::window_registry::WindowRegistry;
use crate::window_state_store::WindowStateStore;
use crate::windows::launcher::LauncherController;
use crate::windows::repository::RepositoryController;
use crate::windows::toasts::Toasts;
use crate::windows::{WindowController, focus_window};

const GIT_DIR_NAME: &str = ".git";

type Windows = WindowRegistry<Rc<LauncherController>, Rc<RepositoryController>>;

pub struct OpenedRepository {
    pub entry: RepositoryEntry,
    pub repository: Repository,
    pub paths: RepositoryPaths,
}

#[derive(Debug, thiserror::Error)]
#[error("{} no longer exists", path.display())]
pub struct FolderMissing {
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{} is set up to run programs", path.display())]
pub struct UntrustedPrograms {
    pub path: PathBuf,
    pub programs: Vec<String>,
}

pub struct AppContext {
    runtime: Handle,
    git: GitCli,
    paths: StorePaths,
    settings: RefCell<Settings>,
    settings_writes: OrderedWrites,
    registry: Arc<Mutex<RepositoryRegistry>>,
    window_states: WindowStateStore,
    accounts: Arc<Accounts>,
    recoveries: Vec<CorruptFile>,
    unusable_git: Option<PathBuf>,
    updates: Updates,
    windows: RefCell<Windows>,
    tab_windows: RefCell<Vec<Rc<TabWindow>>>,
}

impl AppContext {
    pub fn load(paths: StorePaths, runtime: Handle) -> anyhow::Result<Rc<Self>> {
        let github = GitHubAuth::new(GitHubConfig::default(), Box::new(KeyringTokenStore::new()));
        Self::load_with_github(paths, runtime, github)
    }

    pub fn load_with_github(
        paths: StorePaths,
        runtime: Handle,
        github: GitHubAuth,
    ) -> anyhow::Result<Rc<Self>> {
        let settings = Settings::load(&paths)?;
        let registry = RepositoryRegistry::load(&paths)?;
        let window_states = WindowStates::load(&paths)?;
        let accounts = AccountList::load(&paths)?;
        let recoveries: Vec<CorruptFile> = [
            settings.recovered.clone(),
            registry.recovered.clone(),
            window_states.recovered.clone(),
            accounts.recovered.clone(),
        ]
        .into_iter()
        .flatten()
        .collect();
        for recovered in &recoveries {
            tracing::warn!(
                path = %recovered.path.display(),
                backup = %recovered.backup.display(),
                unreadable = ?recovered.unreadable,
                "replaced unreadable parts of a store file with defaults"
            );
        }
        let (git, unusable_git) = locate_git(&settings.value)?;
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
            settings_writes: OrderedWrites::default(),
            registry: Arc::new(Mutex::new(registry.value)),
            accounts: Arc::new(Accounts::new(github, accounts.value)),
            recoveries,
            unusable_git,
            updates: Updates::default(),
            windows: RefCell::new(Windows::default()),
            tab_windows: RefCell::default(),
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

    pub fn update_settings(&self, toasts: &Rc<Toasts>, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings();
        change(&mut settings);
        *self.settings.borrow_mut() = settings.clone();
        self.save_settings(settings, toasts);
        self.show_theme(self.theme());
        for repository in self.repository_windows() {
            repository.settings_changed();
        }
    }

    pub fn theme(&self) -> ThemeChoice {
        ThemeChoice::from(&*self.settings.borrow())
    }

    pub fn registry(&self) -> &Arc<Mutex<RepositoryRegistry>> {
        &self.registry
    }

    pub fn window_states(&self) -> &WindowStateStore {
        &self.window_states
    }

    pub fn accounts(&self) -> &Arc<Accounts> {
        &self.accounts
    }

    pub fn repository_changed(&self, common_dir: &Path, entry: &RepositoryEntry) {
        if let Some(launcher) = self.launcher() {
            launcher.repositories_changed();
        }
        for repository in self.repository_windows() {
            repository.show_changed_entry(common_dir, entry);
            repository.show_accounts(&self.accounts);
            repository.accounts_changed();
        }
        for tabs in self.tab_windows.borrow().iter() {
            tabs.refresh();
        }
    }

    pub fn accounts_changed(&self) {
        if let Some(launcher) = self.launcher() {
            launcher.show_accounts(&self.accounts);
            launcher.accounts_changed();
        }
        for repository in self.repository_windows() {
            repository.show_accounts(&self.accounts);
            repository.accounts_changed();
        }
    }

    fn check_accounts(self: &Rc<Self>) {
        let accounts = Arc::clone(&self.accounts);
        let context = Rc::downgrade(self);
        spawn_future_then(
            &self.runtime,
            async move { accounts.check().await },
            move |()| {
                if let Some(context) = context.upgrade() {
                    context.accounts_changed();
                }
            },
        );
    }

    pub fn unusable_git(&self) -> Option<&Path> {
        self.unusable_git.as_deref()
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
        let closing = Rc::downgrade(&launcher);
        launcher.window().on_close_requested(move || {
            if closing
                .upgrade()
                .is_some_and(|launcher| !launcher.close_requested())
            {
                return CloseRequestResponse::KeepWindowShown;
            }
            after_close(&context, |context| context.launcher_closed());
            CloseRequestResponse::HideWindow
        });
        launcher.window().show()?;
        apply_frame_theme_when_shown(launcher.component(), self.theme().mode);
        self.windows.borrow_mut().set_launcher(launcher);
        self.check_accounts();
        Ok(())
    }

    pub fn focus_open_settings(&self) -> bool {
        let launcher = self.launcher();
        let repositories = self.repository_windows();
        let window = launcher
            .iter()
            .filter(|launcher| launcher.settings_shown())
            .map(|launcher| launcher.window())
            .chain(
                repositories
                    .iter()
                    .filter(|repository| repository.settings_shown())
                    .map(|repository| repository.window()),
            )
            .next();
        if let Some(window) = window
            && let Err(error) = focus_window(window)
        {
            tracing::warn!(%error, "could not show the open settings");
        }
        window.is_some()
    }

    pub fn open_repository(self: &Rc<Self>, path: &Path) -> anyhow::Result<()> {
        self.open_path(path, Destination::NewWindow);
        Ok(())
    }

    pub fn open_in_tab(self: &Rc<Self>, path: &Path, window: &Rc<TabWindow>) {
        self.open_path(path, Destination::Tab(Rc::downgrade(window)));
    }

    fn open_path(self: &Rc<Self>, path: &Path, destination: Destination) {
        let registry = Arc::clone(&self.registry);
        let git = self.git.clone();
        let path = path.to_path_buf();
        let context = Rc::downgrade(self);
        spawn_then(
            &self.runtime,
            move || open_and_register(&registry, &git, &path).map_err(|error| (path, error)),
            move |opened| {
                if let Some(context) = context.upgrade() {
                    context.show_or_report(opened, &destination);
                }
            },
        );
    }

    pub fn open_repository_entry(self: &Rc<Self>, entry: RepositoryEntry) -> anyhow::Result<()> {
        if self.focus_repository(entry.id)? {
            return Ok(());
        }
        let git = self.git.clone();
        let context = Rc::downgrade(self);
        spawn_then(
            &self.runtime,
            move || {
                let opened = open_entry(&git, entry.clone());
                opened.map_err(|error| (entry.path, error))
            },
            move |opened| {
                if let Some(context) = context.upgrade() {
                    context.show_or_report(opened, &Destination::NewWindow);
                }
            },
        );
        Ok(())
    }

    pub fn trust_and_open(self: &Rc<Self>, untrusted: UntrustedPrograms) {
        self.trust_then_open(untrusted, Destination::NewWindow);
    }

    pub fn trust_and_open_in_tab(
        self: &Rc<Self>,
        untrusted: UntrustedPrograms,
        window: &Rc<TabWindow>,
    ) {
        self.trust_then_open(untrusted, Destination::Tab(Rc::downgrade(window)));
    }

    fn trust_then_open(self: &Rc<Self>, untrusted: UntrustedPrograms, destination: Destination) {
        let registry = Arc::clone(&self.registry);
        let git = self.git.clone();
        let context = Rc::downgrade(self);
        spawn_then(
            &self.runtime,
            move || {
                let UntrustedPrograms { path, programs } = untrusted;
                trust(&registry, &path, programs)
                    .and_then(|()| open_and_register(&registry, &git, &path))
                    .map_err(|error| (path, error))
            },
            move |opened| {
                if let Some(context) = context.upgrade() {
                    context.show_or_report(opened, &destination);
                }
            },
        );
    }

    fn show_or_report(
        self: &Rc<Self>,
        opened: Result<OpenedRepository, (PathBuf, anyhow::Error)>,
        destination: &Destination,
    ) {
        let shown = opened.and_then(|opened| {
            let path = opened.entry.path.clone();
            self.show_repository(opened, destination)
                .map_err(|error| (path, error))
        });
        if let Err((path, error)) = shown {
            match destination
                .tab_window()
                .and_then(|window| window.selected())
            {
                Some(repository) => repository.report_open_failure(&error),
                None => self.report_open_failure(&path, &error),
            }
        }
    }

    fn show_repository(
        self: &Rc<Self>,
        opened: OpenedRepository,
        destination: &Destination,
    ) -> anyhow::Result<()> {
        if let Some(launcher) = self.launcher() {
            launcher.repositories_changed();
        }
        if self.focus_repository(opened.entry.id)? {
            return Ok(());
        }
        match destination.tab_window() {
            Some(window) => {
                let id = opened.entry.id;
                self.add_tab(&window, opened)?;
                if let Some(position) = window.position(id) {
                    window.select(position);
                }
            }
            None => {
                self.show_window(opened)?;
            }
        }
        Ok(())
    }

    fn add_tab(
        self: &Rc<Self>,
        window: &Rc<TabWindow>,
        opened: OpenedRepository,
    ) -> anyhow::Result<()> {
        let shown = window.selected();
        let existing = shown.as_ref().map(|shown| shown.window());
        let id = opened.entry.id;
        let repository = RepositoryController::new(self, opened, existing)?;
        window.push(Rc::clone(&repository));
        self.windows.borrow_mut().insert_repository(id, repository);
        if let Some(position) = shown.and_then(|shown| window.position(shown.id())) {
            window.select(position);
        }
        Ok(())
    }

    fn show_window(self: &Rc<Self>, opened: OpenedRepository) -> anyhow::Result<Rc<TabWindow>> {
        let state = self.window_states.get(opened.entry.id);
        let tabs = Rc::new(TabWindow::default());
        self.add_tab(&tabs, opened)?;
        let Some(repository) = tabs.selected() else {
            return Ok(tabs);
        };
        restore_geometry(repository.window(), &state);
        let context = Rc::downgrade(self);
        let closing = Rc::downgrade(&tabs);
        repository.window().on_close_requested(move || {
            let closing = closing.clone();
            after_close(&context, move |context| {
                if let Some(tabs) = closing.upgrade() {
                    context.tab_window_closed(&tabs);
                }
            });
            CloseRequestResponse::HideWindow
        });
        self.tab_windows.borrow_mut().push(Rc::clone(&tabs));
        repository.window().show()?;
        apply_frame_theme_when_shown(repository.component(), self.theme().mode);
        if state.position.is_some() {
            keep_on_screen(repository.window());
        }
        restore_maximized(repository.window(), &state);
        self.track_tabs(&tabs, repository.window());
        self.announce_update();
        Ok(tabs)
    }

    fn track_tabs(self: &Rc<Self>, tabs: &Rc<TabWindow>, window: &slint::Window) {
        let context = Rc::downgrade(self);
        let tabs = Rc::downgrade(tabs);
        track_window(window, move |change| {
            let (Some(context), Some(tabs)) = (context.upgrade(), tabs.upgrade()) else {
                return;
            };
            match change {
                WindowChange::Geometry => {
                    if let Some(repository) = tabs.selected() {
                        let geometry = capture_geometry(repository.window());
                        context
                            .window_states
                            .update(repository.id(), |state| record_geometry(state, geometry));
                    }
                }
                WindowChange::Focus(focused) => tabs.focus_changed(focused),
            }
        });
    }

    fn focus_repository(&self, id: Uuid) -> anyhow::Result<bool> {
        let Some(tabs) = self.tab_window(id) else {
            return Ok(false);
        };
        if let Some(position) = tabs.position(id) {
            tabs.select(position);
        }
        if let Some(repository) = tabs.selected() {
            focus_window(repository.window())?;
        }
        Ok(true)
    }

    pub fn tab_window(&self, id: Uuid) -> Option<Rc<TabWindow>> {
        self.tab_windows
            .borrow()
            .iter()
            .find(|tabs| tabs.position(id).is_some())
            .cloned()
    }

    pub fn close_tab(self: &Rc<Self>, id: Uuid) {
        let Some(tabs) = self.tab_window(id) else {
            return;
        };
        if tabs.len() < 2 {
            if let Some(repository) = tabs.selected() {
                repository
                    .window()
                    .dispatch_event(WindowEvent::CloseRequested);
            }
            return;
        }
        after_close(&Rc::downgrade(self), move |context| {
            let closed = tabs.remove(id);
            context.windows.borrow_mut().remove_repository(id);
            drop(closed);
        });
    }

    pub fn open_group(self: &Rc<Self>, group: &str) {
        let registry = Arc::clone(&self.registry);
        let git = self.git.clone();
        let group = group.to_owned();
        let context = Rc::downgrade(self);
        spawn_then(
            &self.runtime,
            move || open_members(&registry, &git, &group),
            move |members| {
                if let Some(context) = context.upgrade() {
                    context.show_group(members);
                }
            },
        );
    }

    fn show_group(self: &Rc<Self>, members: Vec<GroupMember>) {
        let mut tabs: Option<Rc<TabWindow>> = None;
        let mut elsewhere = Vec::new();
        let mut problems = Vec::new();
        for GroupMember { entry, opened } in members {
            if self.tab_window(entry.id).is_some() {
                elsewhere.push(entry);
                continue;
            }
            let shown = opened.and_then(|opened| match &tabs {
                Some(tabs) => self.add_tab(tabs, opened),
                None => {
                    tabs = Some(self.show_window(opened)?);
                    Ok(())
                }
            });
            if let Err(error) = shown {
                tracing::warn!(%error, "could not open a repository of the group");
                problems.push(group_problem(&entry.display_name, &error));
            }
        }
        if let Some(launcher) = self.launcher() {
            launcher.repositories_changed();
        }
        if let Some(repository) = tabs.as_ref().and_then(|tabs| tabs.selected()) {
            problems.extend(
                elsewhere
                    .iter()
                    .map(|entry| format!("{} is open in another window.", entry.display_name)),
            );
            if !problems.is_empty() {
                repository
                    .toasts()
                    .warning("Not everything was opened", &problems.join("\n"), "");
            }
            return;
        }
        if let Some(entry) = elsewhere.first()
            && let Err(error) = self.focus_repository(entry.id)
        {
            tracing::warn!(%error, "could not show the repository");
        }
        if let Some(launcher) = self.launcher().filter(|_| !problems.is_empty()) {
            launcher.notify(
                Tone::Warning,
                "Could not open the group",
                &problems.join("\n"),
            );
        }
    }

    pub fn shutdown(&self) {
        self.window_states.flush();
        let tabs = std::mem::take(&mut *self.tab_windows.borrow_mut());
        let windows = self.windows.borrow_mut().clear();
        drop(windows);
        drop(tabs);
    }

    pub fn launcher(&self) -> Option<Rc<LauncherController>> {
        self.windows.borrow().launcher().cloned()
    }

    pub fn report_open_failure(self: &Rc<Self>, path: &Path, error: &anyhow::Error) {
        tracing::error!(%error, path = %path.display(), "could not open the repository");
        if let Err(error) = self.open_launcher() {
            tracing::error!(%error, "could not open the launcher");
            return;
        }
        let Some(launcher) = self.launcher() else {
            return;
        };
        if let Some(untrusted) = error.downcast_ref::<UntrustedPrograms>() {
            launcher.ask_for_trust(untrusted.clone());
        } else if error.downcast_ref::<FolderMissing>().is_some() {
            launcher.notify(
                Tone::Warning,
                "Folder not found",
                &format!("{error}. Use Locate… to find it."),
            );
        } else if let Some(gitrooter_git::Error::NotARepository { path }) = error.downcast_ref() {
            launcher.notify(
                Tone::Warning,
                "Not a Git repository",
                &format!(
                    "There is no repository in {}. Open another folder or create a new repository.",
                    path.display()
                ),
            );
        } else {
            launcher.notify(
                Tone::Danger,
                "Could not open the repository",
                &error.to_string(),
            );
        }
    }

    fn save_settings(&self, settings: Settings, toasts: &Rc<Toasts>) {
        let write = self.settings_writes.next();
        let paths = self.paths.clone();
        let toasts = Rc::downgrade(toasts);
        spawn_then(
            &self.runtime,
            move || write.run(|| settings.save(&paths)),
            move |saved| {
                if let (Some(toasts), Err(error)) = (toasts.upgrade(), saved) {
                    toasts.error("Could not save the settings", &error.to_string(), "");
                }
            },
        );
    }

    pub fn show_theme(&self, theme: ThemeChoice) {
        if let Some(launcher) = self.launcher() {
            launcher.apply_theme(theme);
        }
        for repository in self.repository_windows() {
            repository.apply_theme(theme);
        }
    }

    pub fn repository_windows(&self) -> Vec<Rc<RepositoryController>> {
        self.windows
            .borrow()
            .repositories()
            .map(|(_, repository)| Rc::clone(repository))
            .collect()
    }

    fn launcher_closed(&self) {
        let launcher = self.windows.borrow_mut().take_launcher();
        drop(launcher);
        self.show_theme(self.theme());
        self.quit_if_no_windows();
    }

    fn tab_window_closed(&self, tabs: &Rc<TabWindow>) {
        self.tab_windows
            .borrow_mut()
            .retain(|open| !Rc::ptr_eq(open, tabs));
        for repository in tabs.controllers() {
            self.windows.borrow_mut().remove_repository(repository.id());
        }
        self.show_theme(self.theme());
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

enum Destination {
    NewWindow,
    Tab(Weak<TabWindow>),
}

impl Destination {
    fn tab_window(&self) -> Option<Rc<TabWindow>> {
        match self {
            Destination::NewWindow => None,
            Destination::Tab(window) => window.upgrade().filter(|window| window.len() > 0),
        }
    }
}

struct GroupMember {
    entry: RepositoryEntry,
    opened: anyhow::Result<OpenedRepository>,
}

fn open_members(
    registry: &Mutex<RepositoryRegistry>,
    git: &GitCli,
    group: &str,
) -> Vec<GroupMember> {
    let entries: Vec<RepositoryEntry> = lock(registry)
        .group_members(group)
        .into_iter()
        .cloned()
        .collect();
    entries
        .into_iter()
        .map(|entry| GroupMember {
            opened: open_entry(git, entry.clone()).inspect(|_| {
                if let Err(error) = lock(registry).touch_opened(entry.id) {
                    tracing::warn!(%error, "could not save when the repository was opened");
                }
            }),
            entry,
        })
        .collect()
}

fn group_problem(name: &str, error: &anyhow::Error) -> String {
    if error.downcast_ref::<UntrustedPrograms>().is_some() {
        format!("{name} runs programs of its own. Open it by itself to decide about them.")
    } else if error.downcast_ref::<FolderMissing>().is_some() {
        format!("{name}: its folder was not found.")
    } else {
        format!("{name}: {error}")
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

pub(crate) fn open_and_register(
    registry: &Mutex<RepositoryRegistry>,
    git: &GitCli,
    path: &Path,
) -> anyhow::Result<OpenedRepository> {
    if !path.exists() {
        return Err(FolderMissing {
            path: path.to_path_buf(),
        }
        .into());
    }
    let mut repository = Repository::open_with_cli(path, git.clone())?;
    let mut paths = repository.paths();
    let root = repository_root(&paths);
    if paths.work_dir.as_ref() != Some(&root) && paths.common_dir != root {
        repository = Repository::open_with_cli(&root, git.clone())?;
        paths = repository.paths();
    }
    let trusted = lock(registry)
        .find_by_path(&root)
        .map(|entry| entry.trusted_programs.clone())
        .unwrap_or_default();
    check_programs(&repository, &root, &trusted)?;
    let entry = register_opened(registry, &root)?;
    Ok(OpenedRepository {
        entry,
        repository,
        paths,
    })
}

fn repository_root(paths: &RepositoryPaths) -> PathBuf {
    let common_dir = dunce::canonicalize(&paths.common_dir).unwrap_or(paths.common_dir.clone());
    let linked = dunce::canonicalize(&paths.git_dir).unwrap_or(paths.git_dir.clone()) != common_dir;
    match (&paths.work_dir, linked) {
        (Some(work_dir), false) => work_dir.clone(),
        _ if common_dir.file_name() == Some(OsStr::new(GIT_DIR_NAME)) => common_dir
            .parent()
            .map_or_else(|| common_dir.clone(), Path::to_path_buf),
        _ => common_dir,
    }
}

fn open_entry(git: &GitCli, entry: RepositoryEntry) -> anyhow::Result<OpenedRepository> {
    if !entry.path.exists() {
        return Err(FolderMissing { path: entry.path }.into());
    }
    let repository = Repository::open_with_cli(&entry.path, git.clone())?;
    check_programs(&repository, &entry.path, &entry.trusted_programs)?;
    let paths = repository.paths();
    Ok(OpenedRepository {
        entry,
        repository,
        paths,
    })
}

fn check_programs(repository: &Repository, path: &Path, trusted: &[String]) -> anyhow::Result<()> {
    let programs = repository.configured_programs()?;
    if programs.iter().all(|program| trusted.contains(program)) {
        return Ok(());
    }
    Err(UntrustedPrograms {
        path: path.to_path_buf(),
        programs,
    }
    .into())
}

fn trust(
    registry: &Mutex<RepositoryRegistry>,
    path: &Path,
    programs: Vec<String>,
) -> anyhow::Result<()> {
    let mut registry = lock(registry);
    let id = registry.add(path)?.entry().id;
    registry.trust_programs(id, programs)?;
    Ok(())
}

fn lock(registry: &Mutex<RepositoryRegistry>) -> MutexGuard<'_, RepositoryRegistry> {
    registry.lock().unwrap_or_else(PoisonError::into_inner)
}

fn register_opened(
    registry: &Mutex<RepositoryRegistry>,
    path: &Path,
) -> anyhow::Result<RepositoryEntry> {
    let mut registry = lock(registry);
    let added = registry.add(path)?;
    let id = added.entry().id;
    registry.touch_opened(id)?;
    Ok(registry
        .get(id)
        .cloned()
        .unwrap_or_else(|| added.entry().clone()))
}

fn locate_git(settings: &Settings) -> anyhow::Result<(GitCli, Option<PathBuf>)> {
    let askpass = std::env::current_exe()?;
    if let Some(executable) = &settings.git_executable {
        match GitCli::from_executable(executable) {
            Ok(cli) => return Ok((cli.with_askpass(askpass), None)),
            Err(error) => {
                tracing::warn!(%error, executable = %executable.display(), "configured git is unusable");
            }
        }
    }
    let cli = GitCli::locate()?.with_askpass(askpass);
    Ok((cli, settings.git_executable.clone()))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use gitrooter_store::{PalettePreference, ThemePreference};
    use tempfile::TempDir;
    use tokio::runtime::{Builder, Runtime};

    use super::*;
    use crate::accounts::load_without_accounts;
    use crate::{ThemeMode, ThemePalette};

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
        let context = load_without_accounts(paths(&dir), runtime.handle().clone()).unwrap();
        assert!(context.recoveries().is_empty());
        assert_eq!(context.settings(), Settings::default());
        assert_eq!(context.theme().mode, ThemeMode::System);
        assert_eq!(context.theme().palette, ThemePalette::Standard);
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
        let context = load_without_accounts(paths.clone(), runtime.handle().clone()).unwrap();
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
    fn an_unusable_git_setting_is_reported() {
        let dir = TempDir::new().unwrap();
        let runtime = runtime();
        let paths = paths(&dir);
        let missing = dir.path().join("git.exe");
        let mut settings = Settings::default();
        settings.git_executable = Some(missing.clone());
        settings.save(&paths).unwrap();
        let context = load_without_accounts(paths, runtime.handle().clone()).unwrap();
        assert_eq!(context.unusable_git(), Some(missing.as_path()));
    }

    #[test]
    fn settings_updates_are_saved_in_the_background() {
        let dir = TempDir::new().unwrap();
        let paths = paths(&dir);
        let runtime = runtime();
        let context = load_without_accounts(paths.clone(), runtime.handle().clone()).unwrap();
        context.update_settings(&Toasts::new(), |settings| {
            settings.theme = ThemePreference::Dark;
            settings.palette = PalettePreference::Nature;
        });
        assert_eq!(context.theme().mode, ThemeMode::Dark);
        assert_eq!(context.theme().palette, ThemePalette::Nature);
        let started = std::time::Instant::now();
        while Settings::load(&paths).unwrap().value.theme != ThemePreference::Dark {
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn opening_a_subfolder_registers_the_repository_root() {
        let dir = TempDir::new().unwrap();
        let repository = dir.path().join("repo");
        let nested = repository.join("src").join("deep");
        fs::create_dir_all(&nested).unwrap();
        let status = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repository)
            .status()
            .unwrap();
        assert!(status.success());
        let registry = Mutex::new(RepositoryRegistry::load(&paths(&dir)).unwrap().value);
        let git = GitCli::locate().unwrap();
        let from_subfolder = open_and_register(&registry, &git, &nested).unwrap();
        let from_root = open_and_register(&registry, &git, &repository).unwrap();
        assert_eq!(from_subfolder.entry.id, from_root.entry.id);
        assert!(from_root.entry.last_opened.is_some());
        assert_eq!(registry.lock().unwrap().list().len(), 1);
        for args in [
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@example.com",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "first",
            ][..],
            &["worktree", "add", "-q", "-b", "feature", "../linked"][..],
        ] {
            let status = std::process::Command::new("git")
                .args(args)
                .current_dir(&repository)
                .status()
                .unwrap();
            assert!(status.success());
        }
        let linked = open_and_register(&registry, &git, &dir.path().join("linked")).unwrap();
        assert_eq!(linked.entry.id, from_root.entry.id);
        assert_eq!(
            dunce::canonicalize(linked.paths.work_dir.unwrap()).unwrap(),
            dunce::canonicalize(&repository).unwrap()
        );
        let missing = open_and_register(&registry, &git, &dir.path().join("gone"));
        assert!(
            missing
                .err()
                .is_some_and(|error| error.downcast_ref::<FolderMissing>().is_some())
        );
        assert_eq!(registry.lock().unwrap().list().len(), 1);
    }
}
