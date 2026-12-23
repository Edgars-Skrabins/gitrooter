use std::sync::Arc;

use gitrooter_github::Error;
use jiff::Timestamp;
use slint::{ModelRc, SharedString, VecModel};

use super::launcher_handle::LauncherHandle;
use super::remote_rows::{RemoteRow, remote_rows};
use crate::tasks::spawn_ui_future;
use crate::{LauncherRemoteRow, LauncherRemoteStatus, LauncherWindow};

impl LauncherHandle {
    pub fn show_account(&self, window: &LauncherWindow) {
        let account = self
            .accounts
            .token_account(None)
            .filter(|account| !account.refused)
            .map(|account| account.id);
        {
            let mut state = self.state();
            if state.account == account {
                return;
            }
            state.account = account;
            state.remote_requests.outdate();
            state.remote.clear();
        }
        window.set_remote_status(LauncherRemoteStatus::Idle);
        self.render_remote(window);
        self.load_remote(window);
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
        let accounts = Arc::clone(&self.accounts);
        let launcher = self.clone();
        spawn_ui_future(
            &self.runtime,
            self.window.clone(),
            async move {
                accounts
                    .ask(None, |client| async move {
                        client.list_all_repositories().await
                    })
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
                        if let Some(context) = launcher.context.upgrade() {
                            context.accounts_changed();
                        }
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
                remote_rows(&state.remote, &state.remote_query, Timestamp::now()),
                state.remote.len(),
            )
        };
        let rows: Vec<LauncherRemoteRow> = rows.iter().map(view_remote).collect();
        window.set_remote_rows(ModelRc::new(VecModel::from(rows)));
        window.set_remote_count(i32::try_from(count).unwrap_or(i32::MAX));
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
