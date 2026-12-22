use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gitrooter_git::{Error, Remote, Repository};
use slint::ComponentHandle;

use crate::windows::repository::sidebar_menu::MenuItem;
use crate::windows::repository::{Confirmation, RepositoryController};
use crate::{RemoteDialogState, RepositoryDialog};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteAction {
    Add,
    Fetch,
    Edit,
    Rename,
    Remove,
}

impl RemoteAction {
    const ALL: [RemoteAction; 5] = [
        RemoteAction::Add,
        RemoteAction::Fetch,
        RemoteAction::Edit,
        RemoteAction::Rename,
        RemoteAction::Remove,
    ];

    pub fn id(self) -> &'static str {
        match self {
            RemoteAction::Add => "remote.add",
            RemoteAction::Fetch => "remote.fetch",
            RemoteAction::Edit => "remote.edit",
            RemoteAction::Rename => "remote.rename",
            RemoteAction::Remove => "remote.remove",
        }
    }

    pub fn parse(id: &str) -> Option<RemoteAction> {
        RemoteAction::ALL
            .into_iter()
            .find(|action| action.id() == id)
    }
}

pub fn remote_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::action(RemoteAction::Fetch.id(), "Fetch"),
        MenuItem::Separator,
        MenuItem::action(RemoteAction::Edit.id(), "Edit URL…"),
        MenuItem::action(RemoteAction::Rename.id(), "Rename…"),
        MenuItem::Separator,
        MenuItem::danger(RemoteAction::Remove.id(), "Remove…"),
    ]
}

pub fn remotes_header_menu() -> Vec<MenuItem> {
    vec![MenuItem::action(RemoteAction::Add.id(), "Add remote…")]
}

pub fn separate_push_url(remote: &Remote) -> Option<&str> {
    remote
        .push_url
        .as_deref()
        .filter(|push| remote.has_own_push_url && Some(*push) != remote.fetch_url.as_deref())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteForm {
    pub name: String,
    pub url: String,
    pub push_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteChange {
    Add(String, String),
    Rename(String, String),
    SetUrl(String, String),
    SetPushUrl(String, Option<String>),
}

pub fn remote_changes(original: Option<&Remote>, form: &RemoteForm) -> Vec<RemoteChange> {
    let Some(original) = original else {
        let mut changes = vec![RemoteChange::Add(form.name.clone(), form.url.clone())];
        if let Some(push_url) = &form.push_url {
            changes.push(RemoteChange::SetPushUrl(
                form.name.clone(),
                Some(push_url.clone()),
            ));
        }
        return changes;
    };
    let mut changes = Vec::new();
    if original.name != form.name {
        changes.push(RemoteChange::Rename(
            original.name.clone(),
            form.name.clone(),
        ));
    }
    if original.fetch_url.as_deref() != Some(form.url.as_str()) {
        changes.push(RemoteChange::SetUrl(form.name.clone(), form.url.clone()));
    }
    let leftover = original.has_own_push_url && form.push_url.is_none();
    if leftover || separate_push_url(original) != form.push_url.as_deref() {
        changes.push(RemoteChange::SetPushUrl(
            form.name.clone(),
            form.push_url.clone(),
        ));
    }
    changes
}

pub fn after_changes(original: Option<&Remote>, applied: &[RemoteChange]) -> Option<Remote> {
    let mut remote = original.cloned();
    for change in applied {
        match (change, &mut remote) {
            (RemoteChange::Add(name, url), _) => {
                remote = Some(Remote {
                    name: name.clone(),
                    fetch_url: Some(url.clone()),
                    push_url: None,
                    has_own_push_url: false,
                });
            }
            (RemoteChange::Rename(_, name), Some(remote)) => remote.name.clone_from(name),
            (RemoteChange::SetUrl(_, url), Some(remote)) => remote.fetch_url = Some(url.clone()),
            (RemoteChange::SetPushUrl(_, url), Some(remote)) => {
                remote.push_url.clone_from(url);
                remote.has_own_push_url = url.is_some();
            }
            (_, None) => {}
        }
    }
    remote
}

fn apply_change(repository: &Repository, change: &RemoteChange) -> gitrooter_git::Result<()> {
    match change {
        RemoteChange::Add(name, url) => repository.add_remote(name, url),
        RemoteChange::Rename(name, new_name) => repository.rename_remote(name, new_name),
        RemoteChange::SetUrl(name, url) => repository.set_remote_url(name, url),
        RemoteChange::SetPushUrl(name, url) => repository.set_remote_push_url(name, url.as_deref()),
    }
}

pub fn remote_error(error: &Error) -> Option<&'static str> {
    match error {
        Error::InvalidRefName { .. } => Some("This is not a valid remote name."),
        Error::GitFailed { stderr, .. } if stderr.contains("already exists") => {
            Some("A remote with this name already exists.")
        }
        _ => None,
    }
}

#[derive(Default)]
pub struct RemotesState {
    editing: RefCell<Option<Remote>>,
}

impl RepositoryController {
    pub(super) fn remote_command(self: &Rc<Self>, remote: Option<Remote>, action: RemoteAction) {
        if action == RemoteAction::Add {
            self.open_remote_dialog(None, false);
            return;
        }
        let Some(remote) = remote else {
            return;
        };
        match action {
            RemoteAction::Add => {}
            RemoteAction::Fetch => self.fetch_remote(remote.name),
            RemoteAction::Edit => self.open_remote_dialog(Some(remote), true),
            RemoteAction::Rename => self.open_remote_dialog(Some(remote), false),
            RemoteAction::Remove => self.remove_remote(remote.name),
        }
    }

    fn open_remote_dialog(self: &Rc<Self>, remote: Option<Remote>, focus_url: bool) {
        let state = self.workspace.window.global::<RemoteDialogState>();
        state.set_editing(remote.is_some());
        state.set_focus_url(focus_url);
        state.set_error("".into());
        match &remote {
            Some(remote) => {
                let push_url = separate_push_url(remote);
                state.set_name(remote.name.as_str().into());
                state.set_url(remote.fetch_url.clone().unwrap_or_default().into());
                state.set_separate_push(push_url.is_some());
                state.set_push_url(push_url.unwrap_or_default().into());
            }
            None => {
                state.set_name("".into());
                state.set_url("".into());
                state.set_separate_push(false);
                state.set_push_url("".into());
            }
        }
        *self.remotes.editing.borrow_mut() = remote;
        self.workspace.open_dialog(RepositoryDialog::Remote);
    }

    fn save_remote(self: &Rc<Self>, form: RemoteForm) {
        if form.name.is_empty() || form.url.is_empty() || self.workspace.window.get_dialog_busy() {
            return;
        }
        let original = self.remotes.editing.borrow().clone();
        let changes = remote_changes(original.as_ref(), &form);
        if changes.is_empty() {
            self.workspace.close_dialog();
            return;
        }
        let (label, message) = match &original {
            Some(_) => ("Edit remote", format!("{} was updated.", form.name)),
            None => ("Add remote", format!("{} was added.", form.name)),
        };
        self.workspace.window.set_dialog_busy(true);
        let applied = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&applied);
        let work = changes.clone();
        self.run_git_action_then(
            label,
            move |action| {
                work.iter().try_for_each(|change| {
                    apply_change(action.repository(), change)?;
                    counter.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                })
            },
            move |controller, result| {
                controller.workspace.window.set_dialog_busy(false);
                match result {
                    Ok(()) => {
                        controller.remotes.editing.borrow_mut().take();
                        controller.workspace.close_dialog();
                        controller
                            .workspace
                            .toasts
                            .success("Remote saved", &message);
                    }
                    Err(error) => {
                        let applied = &changes[..applied.load(Ordering::SeqCst)];
                        let remote = after_changes(original.as_ref(), applied);
                        controller
                            .workspace
                            .window
                            .global::<RemoteDialogState>()
                            .set_editing(remote.is_some());
                        *controller.remotes.editing.borrow_mut() = remote;
                        if let Some(text) = remote_error(&error) {
                            controller
                                .workspace
                                .window
                                .global::<RemoteDialogState>()
                                .set_error(text.into());
                        }
                    }
                }
            },
        );
    }

    fn fetch_remote(self: &Rc<Self>, name: String) {
        let message = format!("{name} is up to date.");
        self.run_git_action_then(
            format!("Fetch {name}"),
            move |action| {
                let _guard = action.network_guard()?;
                let credential = action.credential_for_remote(&name);
                action.repository().fetch(
                    Some(&name),
                    false,
                    credential.as_ref(),
                    action.reporter(),
                )
            },
            move |controller, result| {
                if result.is_ok() {
                    controller.workspace.toasts.success("Fetched", &message);
                }
            },
        );
    }

    fn remove_remote(self: &Rc<Self>, name: String) {
        let confirmation = Confirmation {
            title: format!("Remove remote {name}?"),
            message: "Its settings and remote-tracking branches are deleted from this repository. The remote repository itself is not changed.".to_owned(),
            confirm_text: "Remove remote".to_owned(),
            danger: true,
        };
        self.confirm(confirmation, move |controller| {
            let message = format!("{name} was removed.");
            controller.run_git_action_then(
                "Remove remote",
                move |action| action.repository().remove_remote(&name),
                move |controller, result| {
                    if result.is_ok() {
                        controller.workspace.toasts.info("Remote removed", &message);
                    }
                },
            );
        });
    }

    pub(super) fn bind_remotes(self: &Rc<Self>) {
        let state = self.workspace.window.global::<RemoteDialogState>();
        let weak = Rc::downgrade(self);
        state.on_save(move |name, url, separate, push_url| {
            if let Some(controller) = weak.upgrade() {
                let push_url = push_url.trim();
                controller.save_remote(RemoteForm {
                    name: name.trim().to_owned(),
                    url: url.trim().to_owned(),
                    push_url: (separate && !push_url.is_empty()).then(|| push_url.to_owned()),
                });
            }
        });
        let weak = Rc::downgrade(self);
        state.on_edited(move || {
            if let Some(controller) = weak.upgrade() {
                controller
                    .workspace
                    .window
                    .global::<RemoteDialogState>()
                    .set_error("".into());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(name: &str, url: &str, push: Option<&str>) -> Remote {
        Remote {
            name: name.to_owned(),
            fetch_url: Some(url.to_owned()),
            push_url: Some(push.unwrap_or(url).to_owned()),
            has_own_push_url: push.is_some(),
        }
    }

    fn form(name: &str, url: &str, push: Option<&str>) -> RemoteForm {
        RemoteForm {
            name: name.to_owned(),
            url: url.to_owned(),
            push_url: push.map(str::to_owned),
        }
    }

    #[test]
    fn push_urls_count_as_separate_only_when_they_differ() {
        assert_eq!(separate_push_url(&remote("o", "a", None)), None);
        assert_eq!(separate_push_url(&remote("o", "a", Some("b"))), Some("b"));
        let rewritten = Remote {
            push_url: Some("ssh://a".to_owned()),
            ..remote("o", "a", None)
        };
        assert_eq!(separate_push_url(&rewritten), None);
    }

    #[test]
    fn a_push_url_equal_to_the_old_url_is_removed_when_the_url_changes() {
        let original = remote("origin", "a", Some("a"));
        assert_eq!(
            remote_changes(Some(&original), &form("origin", "b", None)),
            [
                RemoteChange::SetUrl("origin".to_owned(), "b".to_owned()),
                RemoteChange::SetPushUrl("origin".to_owned(), None),
            ]
        );
    }

    #[test]
    fn retries_start_from_the_changes_that_were_applied() {
        let original = remote("origin", "a", None);
        let wanted = form("upstream", "c", Some("p"));
        let changes = remote_changes(Some(&original), &wanted);
        let renamed = after_changes(Some(&original), &changes[..1]).unwrap();
        assert_eq!(renamed.name, "upstream");
        assert_eq!(remote_changes(Some(&renamed), &wanted), changes[1..]);
        let done = after_changes(Some(&original), &changes).unwrap();
        assert!(remote_changes(Some(&done), &wanted).is_empty());
        let added = remote_changes(None, &wanted);
        let known = after_changes(None, &added[..1]).unwrap();
        assert_eq!(remote_changes(Some(&known), &wanted), added[1..]);
        assert_eq!(after_changes(None, &[]), None);
    }

    #[test]
    fn adding_sets_the_push_url_after_the_remote_exists() {
        assert_eq!(
            remote_changes(None, &form("fork", "a", Some("b"))),
            [
                RemoteChange::Add("fork".to_owned(), "a".to_owned()),
                RemoteChange::SetPushUrl("fork".to_owned(), Some("b".to_owned())),
            ]
        );
        assert_eq!(
            remote_changes(None, &form("fork", "a", None)),
            [RemoteChange::Add("fork".to_owned(), "a".to_owned())]
        );
    }

    #[test]
    fn editing_only_changes_what_differs_under_the_new_name() {
        let original = remote("origin", "a", Some("b"));
        assert!(remote_changes(Some(&original), &form("origin", "a", Some("b"))).is_empty());
        assert_eq!(
            remote_changes(Some(&original), &form("upstream", "c", None)),
            [
                RemoteChange::Rename("origin".to_owned(), "upstream".to_owned()),
                RemoteChange::SetUrl("upstream".to_owned(), "c".to_owned()),
                RemoteChange::SetPushUrl("upstream".to_owned(), None),
            ]
        );
        let plain = remote("origin", "a", None);
        assert_eq!(
            remote_changes(Some(&plain), &form("origin", "a", Some("p"))),
            [RemoteChange::SetPushUrl(
                "origin".to_owned(),
                Some("p".to_owned())
            )]
        );
    }

    #[test]
    fn name_problems_are_shown_in_the_dialog() {
        let invalid = Error::InvalidRefName {
            name: "a b".to_owned(),
        };
        assert!(remote_error(&invalid).unwrap().contains("remote name"));
        let exists = Error::GitFailed {
            args: Vec::new(),
            code: Some(3),
            stderr: "error: remote origin already exists.".to_owned(),
        };
        assert!(remote_error(&exists).unwrap().contains("already exists"));
        assert_eq!(remote_error(&Error::NothingToCommit), None);
    }
}
