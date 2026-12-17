use chrono::Utc;
use gitrooter_github::{Account, DeviceCode, Error, GitHubClient, GitHubConfig};
use slint::{ModelRc, SharedString, VecModel};
use tokio_util::sync::CancellationToken;

use super::initials::initials;
use super::launcher_handle::{LauncherHandle, notify};
use super::remote_rows::{RemoteRow, remote_rows};
use crate::tasks::spawn_ui_future;
use crate::{LauncherRemoteRow, LauncherRemoteStatus, LauncherSignInStage, LauncherWindow, Tone};

impl LauncherHandle {
    pub fn check_account(&self, window: &LauncherWindow) {
        window.set_account_busy(true);
        let github = self.github.clone();
        let launcher = self.clone();
        spawn_ui_future(
            &self.runtime,
            self.window.clone(),
            async move { github.current_account().await },
            move |window, account| {
                window.set_account_busy(false);
                match account {
                    Ok(account) => launcher.set_account(&window, account),
                    Err(error) => {
                        tracing::warn!(%error, "could not check the GitHub account");
                        notify(
                            &window,
                            Tone::Warning,
                            "Could not reach GitHub",
                            &error.to_string(),
                        );
                    }
                }
            },
        );
    }

    pub fn sign_in(&self, window: &LauncherWindow) {
        if !GitHubConfig::default().is_client_id_configured() {
            show_sign_in(window, LauncherSignInStage::NotConfigured);
            return;
        }
        let cancel = CancellationToken::new();
        if let Some(previous) = self.state().sign_in_cancel.replace(cancel.clone()) {
            previous.cancel();
        }
        show_sign_in(window, LauncherSignInStage::Starting);
        let github = self.github.clone();
        let launcher = self.clone();
        spawn_ui_future(
            &self.runtime,
            self.window.clone(),
            async move { github.start_device_flow().await },
            move |window, code| {
                if cancel.is_cancelled() {
                    return;
                }
                match code {
                    Ok(code) => launcher.wait_for_approval(&window, code, cancel),
                    Err(error) => launcher.sign_in_failed(&window, error),
                }
            },
        );
    }

    pub fn cancel_sign_in(&self, window: &LauncherWindow) {
        if let Some(cancel) = self.state().sign_in_cancel.take() {
            cancel.cancel();
        }
        window.set_sign_in_open(false);
        window.invoke_focus_content();
    }

    pub fn sign_out(&self) {
        let github = self.github.clone();
        let launcher = self.clone();
        spawn_ui_future(
            &self.runtime,
            self.window.clone(),
            async move { github.sign_out().await },
            move |window, result| match result {
                Ok(()) => {
                    launcher.set_account(&window, None);
                    notify(&window, Tone::Success, "Signed out of GitHub", "");
                }
                Err(error) => notify(
                    &window,
                    Tone::Danger,
                    "Could not sign out",
                    &error.to_string(),
                ),
            },
        );
    }

    pub fn load_remote(&self, window: &LauncherWindow) {
        let generation = {
            let mut state = self.state();
            if state.account.is_none() {
                return;
            }
            state.remote_generation += 1;
            state.remote_generation
        };
        window.set_remote_status(LauncherRemoteStatus::Loading);
        let github = self.github.clone();
        let launcher = self.clone();
        spawn_ui_future(
            &self.runtime,
            self.window.clone(),
            async move {
                let token = github.token()?.ok_or(Error::Unauthorized)?;
                GitHubClient::new(GitHubConfig::default(), token)
                    .list_all_repositories()
                    .await
            },
            move |window, repositories| {
                if launcher.state().remote_generation != generation {
                    return;
                }
                match repositories {
                    Ok(repositories) => {
                        launcher.state().remote = repositories;
                        window.set_remote_status(LauncherRemoteStatus::Loaded);
                        launcher.render_remote(&window);
                    }
                    Err(Error::Unauthorized) => {
                        launcher.set_account(&window, None);
                        notify(
                            &window,
                            Tone::Warning,
                            "GitHub sign-in expired",
                            "Sign in again to see your repositories.",
                        );
                    }
                    Err(error) => {
                        window.set_remote_error(SharedString::from(error.to_string()));
                        window.set_remote_status(LauncherRemoteStatus::Failed);
                    }
                }
            },
        );
    }

    pub fn set_remote_query(&self, window: &LauncherWindow, query: &str) {
        self.state().remote_query = query.to_string();
        self.render_remote(window);
    }

    pub fn render_remote(&self, window: &LauncherWindow) {
        let (rows, count) = {
            let state = self.state();
            (
                remote_rows(&state.remote, &state.remote_query, Utc::now()),
                state.remote.len(),
            )
        };
        let rows: Vec<LauncherRemoteRow> = rows.iter().map(view_remote).collect();
        window.set_remote_rows(ModelRc::new(VecModel::from(rows)));
        window.set_remote_count(i32::try_from(count).unwrap_or(i32::MAX));
    }

    fn set_account(&self, window: &LauncherWindow, account: Option<Account>) {
        let signed_in = account.is_some();
        {
            let mut state = self.state();
            state.account = account.clone();
            state.remote_generation += 1;
            state.remote.clear();
        }
        let account = account.as_ref();
        let login = account
            .map(|account| account.login.as_str())
            .unwrap_or_default();
        let name = account
            .and_then(|account| account.display_name.as_deref())
            .unwrap_or_default();
        window.set_signed_in(signed_in);
        window.set_account_login(SharedString::from(login));
        window.set_account_name(SharedString::from(name));
        window.set_account_initials(SharedString::from(initials(if name.is_empty() {
            login
        } else {
            name
        })));
        window.set_remote_status(LauncherRemoteStatus::Idle);
        self.render_remote(window);
        if signed_in {
            self.load_remote(window);
        }
    }

    fn wait_for_approval(
        &self,
        window: &LauncherWindow,
        code: DeviceCode,
        cancel: CancellationToken,
    ) {
        window.set_sign_in_code(SharedString::from(code.user_code.as_str()));
        window.set_sign_in_uri(SharedString::from(code.verification_uri.as_str()));
        window.set_sign_in_copied(false);
        window.set_sign_in_stage(LauncherSignInStage::Waiting);
        let github = self.github.clone();
        let launcher = self.clone();
        let token = cancel.clone();
        spawn_ui_future(
            &self.runtime,
            self.window.clone(),
            async move { github.poll_for_token(&code, token).await },
            move |window, account| {
                if cancel.is_cancelled() {
                    return;
                }
                match account {
                    Ok(account) => {
                        launcher.state().sign_in_cancel = None;
                        window.set_sign_in_open(false);
                        notify(
                            &window,
                            Tone::Success,
                            &format!("Signed in as {}", account.login),
                            "",
                        );
                        launcher.set_account(&window, Some(account));
                    }
                    Err(error) => launcher.sign_in_failed(&window, error),
                }
            },
        );
    }

    fn sign_in_failed(&self, window: &LauncherWindow, error: Error) {
        self.state().sign_in_cancel = None;
        match error {
            Error::Cancelled => window.set_sign_in_open(false),
            Error::ClientIdNotConfigured => {
                window.set_sign_in_stage(LauncherSignInStage::NotConfigured)
            }
            error => {
                window.set_sign_in_error(SharedString::from(error.to_string()));
                window.set_sign_in_stage(LauncherSignInStage::Failed);
            }
        }
    }
}

fn show_sign_in(window: &LauncherWindow, stage: LauncherSignInStage) {
    window.set_sign_in_stage(stage);
    window.set_sign_in_error(SharedString::new());
    window.set_sign_in_code(SharedString::new());
    window.set_sign_in_copied(false);
    window.set_sign_in_open(true);
}

fn view_remote(row: &RemoteRow) -> LauncherRemoteRow {
    LauncherRemoteRow {
        index: i32::try_from(row.index).unwrap_or(i32::MAX),
        full_name: SharedString::from(row.full_name.as_str()),
        description: SharedString::from(row.description.as_str()),
        language: SharedString::from(row.language.as_str()),
        updated: SharedString::from(row.updated.as_str()),
        private: row.is_private,
        fork: row.is_fork,
    }
}
