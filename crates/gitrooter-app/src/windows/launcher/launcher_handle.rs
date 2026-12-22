use std::cell::{RefCell, RefMut};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use gitrooter_git::{CancelFlag, GitCli};
use gitrooter_github::{Account, GitHubAuth, RemoteRepository};
use gitrooter_store::RepositoryRegistry;
use slint::SharedString;
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::repository_rows::{RepositoryDetails, RepositorySummary};
use crate::app_context::UntrustedPrograms;
use crate::requests::Requests;
use crate::windows::toasts::Toasts;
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
    pub remote_requests: Requests,
    pub clone_remote: Option<RemoteRepository>,
    pub clone_cancel: Option<CancelFlag>,
    pub sign_in_cancel: Option<CancellationToken>,
    pub untrusted: Option<UntrustedPrograms>,
    pub closing: bool,
}

#[derive(Clone)]
pub struct LauncherHandle {
    pub window: slint::Weak<LauncherWindow>,
    pub state: Rc<RefCell<LauncherState>>,
    pub toasts: Rc<Toasts>,
    pub runtime: Handle,
    pub git: GitCli,
    pub registry: Arc<Mutex<RepositoryRegistry>>,
    pub github: Arc<GitHubAuth>,
}

impl LauncherHandle {
    pub fn state(&self) -> RefMut<'_, LauncherState> {
        self.state.borrow_mut()
    }

    pub fn notify(&self, tone: Tone, title: &str, message: &str) {
        self.toasts.notify(tone, title, message);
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

pub fn parse_id(id: &str) -> Option<Uuid> {
    Uuid::parse_str(id).ok()
}

pub fn with_window<T: 'static>(
    handle: &LauncherHandle,
    action: impl Fn(&LauncherHandle, &LauncherWindow, T) + 'static,
) -> impl Fn(T) + 'static {
    let handle = handle.clone();
    move |value| {
        if let Some(window) = handle.window.upgrade() {
            action(&handle, &window, value);
        }
    }
}

pub fn with_id(
    handle: &LauncherHandle,
    action: impl Fn(&LauncherHandle, &LauncherWindow, Uuid) + 'static,
) -> impl Fn(SharedString) + 'static {
    with_window(handle, move |handle, window, id: SharedString| {
        if let Some(id) = parse_id(&id) {
            action(handle, window, id);
        }
    })
}
