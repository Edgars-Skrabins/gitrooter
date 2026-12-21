use chrono::Utc;
use gitrooter_github::{Account, Error, GitHubClient, GitHubConfig, SecretToken};
use slint::{ModelRc, SharedString, VecModel};
use tokio_util::sync::CancellationToken;

use super::launcher_handle::LauncherHandle;
use super::remote_rows::{RemoteRow, remote_rows};
use crate::initials::initials;
use crate::tasks::spawn_ui_future;
use crate::{LauncherRemoteRow, LauncherRemoteStatus, LauncherWindow, Tone};

const TOKEN_REFUSED: &str = "GitHub did not accept this token. Check that you copied all of it and that it has not expired.";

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
                        launcher.notify(
                            Tone::Warning,
                            "Could not reach GitHub",
                            &error.to_string(),
                        );
                    }
                }
            },
        );
    }

    pub fn show_sign_in(&self, window: &LauncherWindow) {
        window.set_sign_in_error(SharedString::new());
        window.set_sign_in_busy(false);
        window.set_sign_in_open(true);
    }

    pub fn sign_in(&self, window: &LauncherWindow, token: &str) {
        let token = token.trim();
        if token.is_empty() || window.get_sign_in_busy() {
            return;
        }
        let token = SecretToken::new(token.to_string());
        let cancel = CancellationToken::new();
        self.state().sign_in_cancel = Some(cancel.clone());
        window.set_sign_in_error(SharedString::new());
        window.set_sign_in_busy(true);
        let github = self.github.clone();
        let launcher = self.clone();
        spawn_ui_future(
            &self.runtime,
            self.window.clone(),
            async move { cancel.run_until_cancelled(github.sign_in(token)).await },
            move |window, account| {
                if let Some(account) = account {
                    launcher.signed_in(&window, account);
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
                    launcher.notify(Tone::Success, "Signed out of GitHub", "");
                }
                Err(error) => {
                    launcher.notify(Tone::Danger, "Could not sign out", &error.to_string())
                }
            },
        );
    }

    pub fn load_remote(&self, window: &LauncherWindow) {
        let request = {
            let state = self.state();
            if state.account.is_none() {
                return;
            }
            state.remote_requests.start()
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
                if !request.is_latest() {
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
                        launcher.notify(
                            Tone::Warning,
                            "GitHub refused your token",
                            "It expired or was revoked. Sign in with a new one.",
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
            state.remote_requests.outdate();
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
        window.set_account_initials(SharedString::from(initials(name, login)));
        window.set_remote_status(LauncherRemoteStatus::Idle);
        self.render_remote(window);
        if signed_in {
            self.load_remote(window);
        }
    }

    fn signed_in(&self, window: &LauncherWindow, account: gitrooter_github::Result<Account>) {
        self.state().sign_in_cancel = None;
        window.set_sign_in_busy(false);
        match account {
            Ok(account) => {
                window.set_sign_in_open(false);
                window.invoke_focus_content();
                self.notify(
                    Tone::Success,
                    &format!("Signed in as {}", account.login),
                    "",
                );
                self.set_account(window, Some(account));
            }
            Err(Error::Unauthorized) => window.set_sign_in_error(SharedString::from(TOKEN_REFUSED)),
            Err(error) => window.set_sign_in_error(SharedString::from(error.to_string())),
        }
    }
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
