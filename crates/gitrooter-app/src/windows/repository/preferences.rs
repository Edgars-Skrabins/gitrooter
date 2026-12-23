use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, PoisonError};

use gitrooter_git::{Identity, Repository};
use gitrooter_store::{AccountEntry, RepositoryEntry, RepositoryPreferences};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use uuid::Uuid;

use crate::windows::repository::handlers::{handler0, handler1};
use crate::windows::repository::worktrees::filter_choices;
use crate::windows::repository::worktrees::worktree_name;
use crate::windows::repository::{RepositoryController, failure_notice};
use crate::windows::settings::{
    MAX_DIFF_CONTEXT, MAX_FETCH_INTERVAL, account_detail, parse_number, shown_login,
};
use crate::{RepositorySettingsForm, RepositorySettingsState};

const DEFAULT_BRANCH: &str = "The default branch";

fn number(text: &str, name: &str, most: u32) -> Result<Option<u32>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    parse_number(text, most)
        .map(Some)
        .ok_or_else(|| format!("{name} must be a whole number from 0 to {most}, or empty."))
}

fn number_text(value: Option<u32>) -> SharedString {
    value
        .map(|value| value.to_string())
        .unwrap_or_default()
        .into()
}

fn changed_preferences(
    form: &RepositorySettingsForm,
    accounts: &[AccountEntry],
    current: &RepositoryPreferences,
) -> Result<RepositoryPreferences, String> {
    let mut changed = current.clone();
    changed.color = usize::try_from(form.color).ok();
    changed.account = usize::try_from(form.account_index)
        .ok()
        .and_then(|index| accounts.get(index.checked_sub(1)?))
        .map(|account| account.id);
    changed.fetch_interval_minutes =
        number(&form.fetch_interval, "Fetch every", MAX_FETCH_INTERVAL)?;
    changed.diff_context = number(&form.diff_context, "Diff context", MAX_DIFF_CONTEXT)?;
    changed.ignore_whitespace = match form.whitespace_index {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    };
    Ok(changed)
}

fn default_branch_text(default: Option<&str>) -> String {
    match default {
        Some(default) => format!("{DEFAULT_BRANCH} ({default})"),
        None => DEFAULT_BRANCH.to_owned(),
    }
}

struct SavedInGit {
    identity: Identity,
    ssh_key: Option<PathBuf>,
}

fn save_in_git(repository: &Repository, saved: &SavedInGit) -> gitrooter_git::Result<bool> {
    repository.save_own_identity(&saved.identity)?;
    repository.save_own_ssh_key(saved.ssh_key.as_deref())
}

impl RepositoryController {
    fn preferences_ui(&self) -> RepositorySettingsState<'_> {
        self.workspace.window.global::<RepositorySettingsState>()
    }

    pub(super) fn bind_preferences(self: &Rc<Self>) {
        let this = &Rc::downgrade(self);
        let ui = self.preferences_ui();
        ui.on_cancelled(handler0(this, |controller| {
            controller.preferences_ui().set_shown(false);
        }));
        ui.on_branch_filter_edited(handler1(this, |controller, text: SharedString| {
            controller.show_base_choices(&text);
        }));
        ui.on_save(handler1(
            this,
            |controller, form: RepositorySettingsForm| {
                controller.save_preferences(&form);
            },
        ));
    }

    fn registered_entry(&self) -> Option<RepositoryEntry> {
        let context = self.workspace.context()?;
        let registry = context
            .registry()
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        registry.find_by_path(&self.workspace.entry.path).cloned()
    }

    pub(super) fn open_repository_settings(self: &Rc<Self>) {
        let repository = Arc::clone(&self.workspace.repository);
        let weak = Rc::downgrade(self);
        self.workspace.spawn(
            move || {
                let usual = repository.global_identity().unwrap_or_default();
                (usual, repository.own_identity().unwrap_or_default())
            },
            move |(usual, own)| {
                if let Some(controller) = weak.upgrade() {
                    controller.show_repository_settings(usual, own);
                }
            },
        );
    }

    fn show_repository_settings(&self, usual: Identity, own: Identity) {
        let (Some(context), Some(entry)) = (self.workspace.context(), self.registered_entry())
        else {
            self.workspace.toasts.info(
                "No settings for this repository",
                "It was removed from the launcher. Open it again to change its settings.",
            );
            return;
        };
        let general = context.settings();
        let accounts = self.workspace.accounts.list();
        let default = self.workspace.accounts.default_account();
        let preferences = &entry.preferences;
        let mut names = vec![match &default {
            Some(account) => format!("Default account ({})", shown_login(account)),
            None => "Default account (none added yet)".to_owned(),
        }];
        names.extend(
            accounts
                .iter()
                .map(|account| format!("{} · {}", shown_login(account), account_detail(account))),
        );
        let chosen = accounts
            .iter()
            .position(|account| Some(account.id) == preferences.account);
        let ui = self.preferences_ui();
        ui.set_usual_author(usual.name.into());
        ui.set_usual_email(usual.email.into());
        ui.set_usual_fetch_interval(general.fetch_interval_minutes.to_string().into());
        ui.set_usual_diff_context(general.default_diff_context.to_string().into());
        ui.set_usual_ignore_whitespace(general.diff_ignore_whitespace);
        ui.set_default_branch(default_branch_text(self.worktrees.default_base().as_deref()).into());
        ui.set_accounts(ModelRc::new(VecModel::from_iter(
            names.into_iter().map(SharedString::from),
        )));
        ui.set_form(RepositorySettingsForm {
            name: entry.display_name.as_str().into(),
            color: preferences
                .color
                .and_then(|color| i32::try_from(color).ok())
                .unwrap_or(-1),
            author_name: own.name.into(),
            author_email: own.email.into(),
            account_index: chosen
                .and_then(|index| i32::try_from(index + 1).ok())
                .unwrap_or_default(),
            fetch_interval: number_text(preferences.fetch_interval_minutes),
            diff_context: number_text(preferences.diff_context),
            whitespace_index: match preferences.ignore_whitespace {
                None => 0,
                Some(false) => 1,
                Some(true) => 2,
            },
            base_branch: self
                .workspace
                .window_state()
                .worktree_base_branch
                .unwrap_or_default()
                .into(),
        });
        ui.set_error("".into());
        ui.set_busy(false);
        self.show_base_choices("");
        ui.set_shown(true);
    }

    fn show_base_choices(&self, filter: &str) {
        let ui = self.preferences_ui();
        let mut choices = vec![ui.get_default_branch().to_string()];
        choices.extend(self.worktrees.base_choices());
        let shown = filter_choices(&choices, filter);
        ui.set_branches(ModelRc::new(VecModel::from_iter(
            shown.into_iter().map(SharedString::from),
        )));
    }

    fn save_preferences(self: &Rc<Self>, form: &RepositorySettingsForm) {
        let ui = self.preferences_ui();
        let (Some(context), Some(entry)) = (self.workspace.context(), self.registered_entry())
        else {
            return;
        };
        let name = form.name.trim().to_owned();
        if name.is_empty() {
            ui.set_error("The repository needs a name.".into());
            return;
        }
        let accounts = self.workspace.accounts.list();
        let preferences = match changed_preferences(form, &accounts, &entry.preferences) {
            Ok(preferences) => preferences,
            Err(problem) => {
                ui.set_error(problem.into());
                return;
            }
        };
        let saved = SavedInGit {
            identity: Identity {
                name: form.author_name.trim().to_owned(),
                email: form.author_email.trim().to_owned(),
            },
            ssh_key: accounts
                .iter()
                .find(|account| Some(account.id) == preferences.account)
                .and_then(|account| account.ssh_key().cloned()),
        };
        let wants_key = saved.ssh_key.is_some();
        ui.set_error("".into());
        ui.set_busy(true);
        let registry = Arc::clone(context.registry());
        let repository = Arc::clone(&self.workspace.repository);
        let base = form.base_branch.to_string();
        let weak = Rc::downgrade(self);
        self.workspace.spawn(
            move || {
                let key_saved = save_in_git(&repository, &saved)
                    .map_err(|error| failure_notice("Git configuration", &error).message)?;
                store(&registry, entry.id, &name, preferences)
                    .map(|entry| (entry, key_saved))
                    .map_err(|error| error.to_string())
            },
            move |result| {
                if let Some(controller) = weak.upgrade() {
                    controller.preferences_saved(result, wants_key, &base);
                }
            },
        );
    }

    fn preferences_saved(
        self: &Rc<Self>,
        result: Result<(RepositoryEntry, bool), String>,
        wants_key: bool,
        base: &str,
    ) {
        let ui = self.preferences_ui();
        ui.set_busy(false);
        let (entry, key_saved) = match result {
            Ok(saved) => saved,
            Err(problem) => {
                ui.set_error(problem.into());
                return;
            }
        };
        ui.set_shown(false);
        self.worktrees
            .set_base(Some(base).filter(|base| !base.is_empty()));
        if let Some(context) = self.workspace.context() {
            context.repository_changed(&self.workspace.paths.common_dir, &entry);
        }
        if wants_key && !key_saved {
            self.workspace.toasts.info(
                "Git keeps its own SSH command",
                "This repository already sets core.sshCommand, so the key of the account is not used for it.",
            );
        }
    }

    pub fn show_changed_entry(self: &Rc<Self>, common_dir: &Path, entry: &RepositoryEntry) {
        if self.workspace.paths.common_dir != common_dir {
            return;
        }
        let name = if self.workspace.entry.id == entry.id {
            entry.display_name.clone()
        } else {
            worktree_name(&entry.display_name, &self.workspace.entry.path)
        };
        self.workspace
            .window
            .set_repository_name(name.as_str().into());
        *self.workspace.name.borrow_mut() = name;
        self.workspace
            .preferences
            .borrow_mut()
            .clone_from(&entry.preferences);
        self.show_diff_settings();
        self.view(self.workspace.window.get_selected_tab())
            .on_diff(crate::windows::repository::diff_panes::DiffEvent::OptionsChanged);
        self.settings_changed();
        self.refresh();
    }
}

fn store(
    registry: &std::sync::Mutex<gitrooter_store::RepositoryRegistry>,
    id: Uuid,
    name: &str,
    preferences: RepositoryPreferences,
) -> gitrooter_store::Result<RepositoryEntry> {
    let mut registry = registry.lock().unwrap_or_else(PoisonError::into_inner);
    registry.rename(id, name)?;
    registry.set_preferences(id, preferences)?;
    registry
        .get(id)
        .cloned()
        .ok_or(gitrooter_store::Error::RepositoryNotFound(id))
}

#[cfg(test)]
mod tests {
    use gitrooter_store::AccountAccess;

    use super::*;

    #[test]
    fn empty_fields_leave_the_general_settings_in_charge() {
        let form = RepositorySettingsForm {
            color: -1,
            fetch_interval: " ".into(),
            ..RepositorySettingsForm::default()
        };
        let current = RepositoryPreferences::default();
        assert_eq!(changed_preferences(&form, &[], &current), Ok(current));
    }

    #[test]
    fn chosen_values_are_kept_per_repository() {
        let account = AccountEntry::new("dana", "", AccountAccess::Token { github_id: 7 });
        let form = RepositorySettingsForm {
            color: 3,
            account_index: 1,
            fetch_interval: "0".into(),
            diff_context: " 8 ".into(),
            whitespace_index: 2,
            ..RepositorySettingsForm::default()
        };
        let accounts = [account.clone()];
        let current = RepositoryPreferences::default();
        let changed = changed_preferences(&form, &accounts, &current).unwrap();
        assert_eq!(changed.color, Some(3));
        assert_eq!(changed.account, Some(account.id));
        assert_eq!(changed.fetch_interval_minutes, Some(0));
        assert_eq!(changed.diff_context, Some(8));
        assert_eq!(changed.ignore_whitespace, Some(true));
        let wrong = RepositorySettingsForm {
            diff_context: "101".into(),
            ..form
        };
        assert!(changed_preferences(&wrong, &accounts, &current).is_err());
    }
}
