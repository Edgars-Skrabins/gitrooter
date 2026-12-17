use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use gitrooter_git::{CancelFlag, GitCli};
use gitrooter_github::{Account, GitHubAuth, RemoteRepository};
use gitrooter_store::RepositoryRegistry;
use slint::SharedString;
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::repository_rows::{RepositoryDetails, RepositorySummary};
use crate::{LauncherWindow, Tone};

#[derive(Default)]
pub struct LauncherState {
    pub repositories: Vec<RepositorySummary>,
    pub details: HashMap<Uuid, RepositoryDetails>,
    pub query: String,
    pub path_chars: usize,
    pub account: Option<Account>,
    pub remote: Vec<RemoteRepository>,
    pub remote_query: String,
    pub remote_generation: u64,
    pub clone_remote: Option<RemoteRepository>,
    pub clone_cancel: Option<CancelFlag>,
    pub sign_in_cancel: Option<CancellationToken>,
    pub closing: bool,
}

#[derive(Clone)]
pub struct LauncherHandle {
    pub window: slint::Weak<LauncherWindow>,
    pub state: Arc<Mutex<LauncherState>>,
    pub runtime: Handle,
    pub git: GitCli,
    pub registry: Arc<Mutex<RepositoryRegistry>>,
    pub github: Arc<GitHubAuth>,
}

impl LauncherHandle {
    pub fn state(&self) -> MutexGuard<'_, LauncherState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn registry(&self) -> MutexGuard<'_, RepositoryRegistry> {
        self.registry.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn cancel_all(&self) {
        let mut state = self.state();
        if let Some(cancel) = state.clone_cancel.take() {
            cancel.cancel();
        }
        if let Some(cancel) = state.sign_in_cancel.take() {
            cancel.cancel();
        }
    }
}

pub fn notify(window: &LauncherWindow, tone: Tone, title: &str, message: &str) {
    window.set_toast_open(false);
    window.set_toast_tone(tone);
    window.set_toast_title(SharedString::from(title));
    window.set_toast_message(SharedString::from(message));
    window.set_toast_open(true);
}

pub fn parse_id(id: &str) -> Option<Uuid> {
    Uuid::parse_str(id).ok()
}
