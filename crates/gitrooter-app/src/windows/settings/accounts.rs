use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::{CancelFlag, SshKey, ssh_keys};
use gitrooter_github::SecretToken;
use gitrooter_store::{AccountAccess, AccountEntry};
use slint::{ComponentHandle, Global, Model, ModelRc, SharedString, VecModel};
use uuid::Uuid;

use super::SettingsHandle;
use crate::accounts::Accounts;
use crate::app_context::AppContext;
use crate::initials::initials;
use crate::path_display::folder_name;
use crate::tasks::{spawn_future_then, spawn_then};
use crate::windows::file_picker::pick_file;
use crate::windows::system_open::open_address;
use crate::windows::toasts::Toasts;
use crate::{AccountRow, KeyRow, SettingsState, Tone};

const NEW_TOKEN_PAGE: &str =
    "https://github.com/settings/tokens/new?scopes=repo&description=GitRooter";
const TOKEN_REFUSED: &str = "GitHub did not accept this token. Check that you copied all of it and that it has not expired.";
const UNKNOWN_LOGIN: &str = "GitHub account";
const SSH_FOLDER: &str = ".ssh";

pub fn wire<C>(state: &SettingsState, handle: &SettingsHandle<C>)
where
    C: ComponentHandle + 'static,
    for<'a> SettingsState<'a>: Global<'a, C>,
{
    wire_adding(state, handle);
    wire_list(state, handle);
    let toasts = Rc::clone(&handle.toasts);
    state.on_create_token(move || {
        if let Err(error) = open_address(NEW_TOKEN_PAGE) {
            toasts.notify(
                Tone::Danger,
                "Could not open the browser",
                &error.to_string(),
            );
        }
    });
}

fn wire_adding<C>(state: &SettingsState, handle: &SettingsHandle<C>)
where
    C: ComponentHandle + 'static,
    for<'a> SettingsState<'a>: Global<'a, C>,
{
    let add_handle = handle.clone();
    state.on_add_account(handle.handler(move |state, context| {
        if !state.get_open() && context.focus_open_settings() {
            return;
        }
        state.set_account_with_key(false);
        state.set_account_error(SharedString::new());
        state.set_account_open(true);
        let handle = add_handle.clone();
        spawn_then(context.runtime(), keys_of_this_computer, move |keys| {
            handle.with(|state, _| show_keys(state, &keys));
        });
    }));
    let token_handle = handle.clone();
    state.on_submit_token(move |token| {
        token_handle.with(|state, context| {
            let token = token.trim();
            if token.is_empty() || state.get_account_busy() {
                return;
            }
            let token = SecretToken::new(token.to_owned());
            let cancel = start(state, &token_handle);
            let accounts = Arc::clone(context.accounts());
            let handle = token_handle.clone();
            let cancelled = cancel.clone();
            spawn_future_then(
                context.runtime(),
                async move { accounts.add_token(token).await },
                move |added| finish(&handle, &cancelled, added),
            );
        });
    });
    let key_handle = handle.clone();
    state.on_submit_key(move |key| {
        key_handle.with(|state, context| {
            if key.is_empty() || state.get_account_busy() {
                return;
            }
            let cancel = start(state, &key_handle);
            let accounts = Arc::clone(context.accounts());
            let git = context.git().clone();
            let handle = key_handle.clone();
            let cancelled = cancel.clone();
            spawn_then(
                context.runtime(),
                move || accounts.add_ssh_key(&git, Path::new(key.as_str()), &cancel),
                move |added| finish(&handle, &cancelled, added),
            );
        });
    });
    let browse_handle = handle.clone();
    state.on_browse_key(move || {
        let handle = browse_handle.clone();
        let folder = std::env::home_dir().map(|home| home.join(SSH_FOLDER));
        pick_file("Choose a private key", folder.as_deref(), move |path| {
            handle.with(|state, _| choose_key(state, &path));
        });
    });
    let cancel_handle = handle.clone();
    state.on_cancel_account(handle.handler(move |state, _| {
        if let Some(cancel) = cancel_handle.adding.take() {
            cancel.cancel();
        }
        state.set_account_busy(false);
        state.set_account_open(false);
    }));
}

fn wire_list<C>(state: &SettingsState, handle: &SettingsHandle<C>)
where
    C: ComponentHandle + 'static,
    for<'a> SettingsState<'a>: Global<'a, C>,
{
    let default_handle = handle.clone();
    state.on_make_default(move |id| {
        change_accounts(&default_handle, &id, |accounts, id| {
            accounts.set_default(id)
        });
    });
    let ask_handle = handle.clone();
    state.on_ask_to_remove(move |id| {
        ask_handle.with(|state, context| {
            let account = Uuid::parse_str(&id)
                .ok()
                .and_then(|id| context.accounts().get(id));
            if let Some(account) = account {
                state.set_removal_title(format!("Remove {}?", shown_login(&account)).into());
                state.set_removal_message(removal_message(&account).into());
                state.set_removal_id(id);
            }
        });
    });
    let remove_handle = handle.clone();
    state.on_remove_account(move |id| {
        remove_handle.with(|state, _| state.set_removal_id(SharedString::new()));
        change_accounts(&remove_handle, &id, Accounts::remove);
    });
}

fn change_accounts<C>(
    handle: &SettingsHandle<C>,
    id: &str,
    change: impl FnOnce(&Accounts, Uuid) -> anyhow::Result<()> + Send + 'static,
) where
    C: ComponentHandle + 'static,
    for<'a> SettingsState<'a>: Global<'a, C>,
{
    let Ok(id) = Uuid::parse_str(id) else {
        return;
    };
    handle.with(|_, context| {
        let accounts = Arc::clone(context.accounts());
        let handle = handle.clone();
        spawn_then(
            context.runtime(),
            move || change(&accounts, id),
            move |changed| {
                handle.with(|_, context| context.accounts_changed());
                if let Err(error) = changed {
                    handle.toasts.notify(
                        Tone::Danger,
                        "Could not change the accounts",
                        &format!("{error:#}"),
                    );
                }
            },
        );
    });
}

fn start<C: ComponentHandle>(state: &SettingsState, handle: &SettingsHandle<C>) -> CancelFlag {
    let cancel = CancelFlag::new();
    handle.adding.replace(Some(cancel.clone()));
    state.set_account_error(SharedString::new());
    state.set_account_busy(true);
    cancel
}

fn finish<C>(handle: &SettingsHandle<C>, cancel: &CancelFlag, added: anyhow::Result<AccountEntry>)
where
    C: ComponentHandle + 'static,
    for<'a> SettingsState<'a>: Global<'a, C>,
{
    handle.with(|state, context| {
        if added.is_ok() {
            context.accounts_changed();
        }
        if cancel.is_cancelled() {
            return;
        }
        state.set_account_busy(false);
        match added {
            Ok(account) => {
                state.set_account_open(false);
                report_added(&handle.toasts, context, &account);
            }
            Err(error) => state.set_account_error(failure_text(&error).into()),
        }
    });
}

fn report_added(toasts: &Rc<Toasts>, context: &AppContext, account: &AccountEntry) {
    let is_default = context
        .accounts()
        .default_account()
        .is_some_and(|default| default.id == account.id);
    let message = if is_default {
        "It is used for every repository."
    } else {
        "It is not the default account."
    };
    toasts.notify(
        Tone::Success,
        &format!("Added {}", shown_login(account)),
        message,
    );
}

fn failure_text(error: &anyhow::Error) -> String {
    match error.downcast_ref::<gitrooter_github::Error>() {
        Some(gitrooter_github::Error::Unauthorized) => TOKEN_REFUSED.to_owned(),
        _ => format!("{error:#}"),
    }
}

fn keys_of_this_computer() -> Vec<SshKey> {
    std::env::home_dir()
        .map(|home| ssh_keys(&home.join(SSH_FOLDER)))
        .unwrap_or_default()
}

fn show_keys(state: &SettingsState, keys: &[SshKey]) {
    let rows: Vec<KeyRow> = keys
        .iter()
        .map(|key| {
            let name = folder_name(&key.path);
            let detail = if key.comment.is_empty() {
                &key.kind
            } else {
                &key.comment
            };
            key_row(&key.path, format!("{name} ({detail})"))
        })
        .collect();
    set_keys(state, rows, 0);
}

fn choose_key(state: &SettingsState, path: &Path) {
    let mut rows: Vec<KeyRow> = state.get_keys().iter().collect();
    let shown = path.display().to_string();
    let index = rows
        .iter()
        .position(|row| row.path == shown)
        .unwrap_or_else(|| {
            rows.push(key_row(path, shown));
            rows.len() - 1
        });
    set_keys(state, rows, index);
}

fn key_row(path: &Path, name: String) -> KeyRow {
    KeyRow {
        path: path.display().to_string().into(),
        name: name.into(),
    }
}

fn set_keys(state: &SettingsState, rows: Vec<KeyRow>, selected: usize) {
    let names: Vec<SharedString> = rows.iter().map(|row| row.name.clone()).collect();
    let selected = if rows.is_empty() {
        -1
    } else {
        i32::try_from(selected).unwrap_or(-1)
    };
    state.set_keys(ModelRc::new(VecModel::from(rows)));
    state.set_key_names(ModelRc::new(VecModel::from(names)));
    state.set_key_index(selected);
}

pub fn show_accounts(state: &SettingsState, accounts: &Accounts, chosen: Option<Uuid>) {
    let default = accounts.default_account();
    let default_id = default.as_ref().map(|account| account.id);
    let rows: Vec<AccountRow> = accounts
        .list()
        .iter()
        .map(|account| account_row(account, default_id))
        .collect();
    state.set_accounts(ModelRc::new(VecModel::from(rows)));
    state.set_default_account(
        default
            .map(|account| account_row(&account, default_id))
            .unwrap_or_default(),
    );
    state.set_github_login(
        accounts
            .token_account(chosen)
            .map(|account| shown_login(&account).to_owned())
            .unwrap_or_default()
            .into(),
    );
    state.set_github_readiness(accounts.readiness(chosen));
}

fn account_row(account: &AccountEntry, default: Option<Uuid>) -> AccountRow {
    let login = shown_login(account);
    AccountRow {
        id: account.id.to_string().into(),
        login: login.into(),
        initials: initials(&account.name, login).into(),
        detail: detail(account).into(),
        with_key: account.ssh_key().is_some(),
        is_default: default == Some(account.id),
        refused: account.refused,
    }
}

pub fn shown_login(account: &AccountEntry) -> &str {
    if account.login.is_empty() {
        UNKNOWN_LOGIN
    } else {
        &account.login
    }
}

pub fn detail(account: &AccountEntry) -> String {
    match &account.access {
        AccountAccess::Token { .. } if account.name.is_empty() => "Access token".to_owned(),
        AccountAccess::Token { .. } => format!("Access token · {}", account.name),
        AccountAccess::Ssh { key } => format!("SSH key · {}", key.display()),
    }
}

fn removal_message(account: &AccountEntry) -> &'static str {
    match account.access {
        AccountAccess::Token { .. } => {
            "Its access token is deleted from this computer. On GitHub the token stays valid until you delete it there."
        }
        AccountAccess::Ssh { .. } => {
            "GitRooter stops using its SSH key. The key itself stays where it is."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_say_how_they_connect() {
        let token = AccountEntry::new("octocat", "Mona", AccountAccess::Token { github_id: 1 });
        let row = account_row(&token, Some(token.id));
        assert_eq!(row.detail, "Access token · Mona");
        assert!(row.is_default);
        let key = AccountAccess::Ssh {
            key: "id_work".into(),
        };
        let row = account_row(&AccountEntry::new("", "", key), Some(token.id));
        assert_eq!(row.login, UNKNOWN_LOGIN);
        assert_eq!(row.detail, "SSH key · id_work");
        assert!(row.with_key && !row.is_default);
    }
}
