use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gitrooter_github::RepositoryName;
use slint::{SharedString, Timer, TimerMode};
use tokio::sync::mpsc::unbounded_channel;
use tokio_util::sync::CancellationToken;

use super::AppContext;
use crate::tasks::{receive_on_ui, spawn_future_then};
use crate::updates::{Installation, ReadyUpdate, Update, download, newer_release};
use crate::{LauncherUpdate, LauncherUpdatePhase};

const OWNER: &str = "Edgars-Skrabins";
const NAME: &str = "gitrooter";
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const IDLE_CHECK_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(super) struct Updates {
    state: RefCell<UpdateState>,
    schedule: Timer,
    idle_check: Timer,
}

#[derive(Default)]
struct UpdateState {
    available: Option<Update>,
    phase: LauncherUpdatePhase,
    progress: f32,
    error: String,
    announced: bool,
    cancel: Option<CancellationToken>,
    ready: Option<ReadyUpdate>,
}

impl AppContext {
    pub fn schedule_update_checks(self: &Rc<Self>) {
        let updates_dir = self.paths.updates_dir();
        self.runtime
            .spawn_blocking(move || Installation::detect().remove_leftovers(&updates_dir));
        self.check_for_updates_if_wanted();
        let context = Rc::downgrade(self);
        self.updates
            .schedule
            .start(TimerMode::Repeated, CHECK_INTERVAL, move || {
                if let Some(context) = context.upgrade() {
                    context.check_for_updates_if_wanted();
                }
            });
    }

    fn check_for_updates_if_wanted(self: &Rc<Self>) {
        if self.settings.borrow().check_for_updates {
            self.look_for_update(false);
        }
    }

    pub fn check_for_updates(self: &Rc<Self>) {
        self.look_for_update(true);
    }

    fn look_for_update(self: &Rc<Self>, asked: bool) {
        let phase = self.updates.state.borrow().phase;
        if matches!(
            phase,
            LauncherUpdatePhase::Checking
                | LauncherUpdatePhase::Downloading
                | LauncherUpdatePhase::Waiting
        ) {
            return;
        }
        self.set_update_phase(LauncherUpdatePhase::Checking);
        let feed = self.github.releases();
        let context = Rc::downgrade(self);
        spawn_future_then(
            &self.runtime,
            async move { feed.latest(&RepositoryName::new(OWNER, NAME)).await },
            move |release| {
                let Some(context) = context.upgrade() else {
                    return;
                };
                match release {
                    Ok(release) => {
                        context.updates.state.borrow_mut().available =
                            release.and_then(|release| {
                                let installation = Installation::detect();
                                newer_release(env!("CARGO_PKG_VERSION"), &installation, &release)
                            });
                        context.set_update_phase(LauncherUpdatePhase::Checked);
                        context.announce_update();
                    }
                    Err(error) if asked => context.update_failed(&error.to_string()),
                    Err(error) => {
                        tracing::warn!(%error, "could not check for a new version");
                        context.set_update_phase(LauncherUpdatePhase::Idle);
                    }
                }
            },
        );
    }

    pub fn install_update(self: &Rc<Self>) {
        let cancel = CancellationToken::new();
        let package = {
            let mut state = self.updates.state.borrow_mut();
            if state.cancel.is_some() {
                return;
            }
            let Some(package) = state
                .available
                .as_ref()
                .and_then(|update| update.package.clone())
            else {
                return;
            };
            state.cancel = Some(cancel.clone());
            state.progress = 0.0;
            package
        };
        self.set_update_phase(LauncherUpdatePhase::Downloading);
        let (sender, receiver) = unbounded_channel();
        let context = Rc::downgrade(self);
        receive_on_ui(receiver, move |progress| {
            if let Some(context) = context.upgrade() {
                context.updates.state.borrow_mut().progress = progress;
                context.show_update();
            }
        });
        let feed = self.github.releases();
        let installation = Installation::detect();
        let target = installation.package_path(&self.paths.updates_dir());
        let ready = ReadyUpdate::new(installation, target.clone());
        let context = Rc::downgrade(self);
        spawn_future_then(
            &self.runtime,
            async move {
                cancel
                    .run_until_cancelled(download(&feed, &package, &target, &sender))
                    .await
            },
            move |downloaded| {
                let Some(context) = context.upgrade() else {
                    return;
                };
                match downloaded {
                    Some(Ok(())) => context.wait_until_idle(ready),
                    Some(Err(error)) => {
                        context.updates.state.borrow_mut().cancel = None;
                        context.update_failed(&error.to_string());
                    }
                    None => context.set_update_phase(LauncherUpdatePhase::Checked),
                }
            },
        );
    }

    pub fn cancel_update(&self) {
        let cancel = self.updates.state.borrow_mut().cancel.take();
        if let Some(cancel) = cancel {
            cancel.cancel();
            self.updates.idle_check.stop();
            self.set_update_phase(LauncherUpdatePhase::Checked);
        }
    }

    fn wait_until_idle(self: &Rc<Self>, ready: ReadyUpdate) {
        if self.updates.state.borrow().cancel.is_none() {
            return;
        }
        if !self.is_busy() {
            self.quit_for_update(ready);
            return;
        }
        self.set_update_phase(LauncherUpdatePhase::Waiting);
        let context = Rc::downgrade(self);
        self.updates
            .idle_check
            .start(TimerMode::Repeated, IDLE_CHECK_INTERVAL, move || {
                if let Some(context) = context.upgrade()
                    && !context.is_busy()
                {
                    context.updates.idle_check.stop();
                    context.quit_for_update(ready.clone());
                }
            });
    }

    fn quit_for_update(&self, ready: ReadyUpdate) {
        self.updates.state.borrow_mut().ready = Some(ready);
        if let Err(error) = slint::quit_event_loop() {
            tracing::error!(%error, "could not quit the event loop");
        }
    }

    pub fn take_ready_update(&self) -> Option<ReadyUpdate> {
        self.updates.state.borrow_mut().ready.take()
    }

    fn is_busy(&self) -> bool {
        self.launcher().is_some_and(|launcher| launcher.is_busy())
            || self
                .repository_windows()
                .iter()
                .any(|repository| repository.is_busy())
    }

    pub fn update_page(&self) -> Option<String> {
        let state = self.updates.state.borrow();
        state.available.as_ref().map(|update| update.page.clone())
    }

    fn update_failed(&self, error: &str) {
        tracing::warn!(error, "the update failed");
        self.updates.state.borrow_mut().error = error.to_owned();
        self.set_update_phase(LauncherUpdatePhase::Failed);
    }

    fn set_update_phase(&self, phase: LauncherUpdatePhase) {
        self.updates.state.borrow_mut().phase = phase;
        self.show_update();
    }

    fn show_update(&self) {
        if let Some(launcher) = self.launcher() {
            launcher.show_update(self.update_view());
        }
    }

    pub fn update_view(&self) -> LauncherUpdate {
        let state = self.updates.state.borrow();
        let available = state.available.as_ref();
        LauncherUpdate {
            version: available
                .map(|update| SharedString::from(update.version.as_str()))
                .unwrap_or_default(),
            installable: available.is_some_and(|update| update.package.is_some()),
            phase: state.phase,
            progress: state.progress,
            error: SharedString::from(state.error.as_str()),
        }
    }

    pub(super) fn announce_update(&self) {
        let mut state = self.updates.state.borrow_mut();
        if state.announced {
            return;
        }
        let Some(update) = &state.available else {
            return;
        };
        if let Some(repository) = self.repository_windows().first() {
            repository.toasts().new_version(&update.version);
            state.announced = true;
        }
    }

    pub fn open_update(self: &Rc<Self>) -> anyhow::Result<()> {
        self.open_launcher()?;
        if let Some(launcher) = self.launcher() {
            launcher.open_update();
        }
        Ok(())
    }
}
