use std::cmp::Reverse;
use std::rc::Rc;
use std::time::Duration;

use gitrooter_git::{CommitId, Error, Remote, Tag};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, VecModel};

use crate::windows::repository::sidebar::tag_id;
use crate::windows::repository::sidebar_menu::MenuItem;
use crate::windows::repository::{Confirmation, RepositoryController};
use crate::{RepositoryDialog, TagDialogState, WorkspaceTab};

const DEFAULT_REMOTE: &str = "origin";
const REVEAL_DELAY: Duration = Duration::from_millis(50);
const CREATE: &str = "tag.create";
const CHECKOUT: &str = "tag.checkout";
const PUSH: &str = "tag.push:";
const DELETE: &str = "tag.delete";
const DELETE_REMOTE: &str = "tag.delete-remote:";
const COPY_NAME: &str = "tag.copy-name";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagAction<'a> {
    Create,
    Checkout,
    Push(&'a str),
    Delete,
    DeleteRemote(&'a str),
    CopyName,
}

impl<'a> TagAction<'a> {
    pub fn parse(id: &'a str) -> Option<TagAction<'a>> {
        if let Some(remote) = id.strip_prefix(PUSH) {
            return Some(TagAction::Push(remote));
        }
        if let Some(remote) = id.strip_prefix(DELETE_REMOTE) {
            return Some(TagAction::DeleteRemote(remote));
        }
        match id {
            CREATE => Some(TagAction::Create),
            CHECKOUT => Some(TagAction::Checkout),
            DELETE => Some(TagAction::Delete),
            COPY_NAME => Some(TagAction::CopyName),
            _ => None,
        }
    }
}

pub fn tag_menu(remotes: &[Remote]) -> Vec<MenuItem> {
    let mut items = vec![
        MenuItem::action(CHECKOUT, "Check out (detached)"),
        MenuItem::Separator,
    ];
    if remotes.is_empty() {
        items.push(MenuItem::disabled(PUSH, "Push (no remotes)"));
    }
    items.extend(
        remotes
            .iter()
            .map(|remote| MenuItem::action(format!("{PUSH}{}", remote.name), push_text(remote))),
    );
    items.push(MenuItem::Separator);
    items.push(MenuItem::action(COPY_NAME, "Copy name"));
    items.push(MenuItem::Separator);
    items.push(MenuItem::danger(DELETE, "Delete locally…"));
    items.extend(remotes.iter().map(|remote| {
        MenuItem::danger(
            format!("{DELETE_REMOTE}{}", remote.name),
            format!("Delete from {}…", remote.name),
        )
    }));
    items
}

fn push_text(remote: &Remote) -> String {
    format!("Push to {}", remote.name)
}

pub fn tags_header_menu() -> Vec<MenuItem> {
    vec![MenuItem::action(CREATE, "Create tag…")]
}

pub fn newest_first<'a>(tags: impl IntoIterator<Item = &'a Tag>) -> Vec<&'a Tag> {
    let mut tags: Vec<&Tag> = tags.into_iter().collect();
    tags.sort_by(|a, b| {
        let newest = Reverse(a.time.map(|time| time.seconds));
        newest
            .cmp(&Reverse(b.time.map(|time| time.seconds)))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    tags
}

pub fn default_remote(remotes: &[Remote], upstream: Option<&str>) -> Option<usize> {
    let upstream_remote = upstream.and_then(|upstream| {
        remotes.iter().position(|remote| {
            upstream
                .strip_prefix(remote.name.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        })
    });
    upstream_remote
        .or_else(|| {
            remotes
                .iter()
                .position(|remote| remote.name == DEFAULT_REMOTE)
        })
        .or_else(|| (!remotes.is_empty()).then_some(0))
}

pub fn tag_error(error: &Error) -> Option<&'static str> {
    match error {
        Error::InvalidRefName { .. } => Some("This is not a valid tag name."),
        Error::InvalidRevision { .. } => Some("The commit was not found."),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagRequest {
    pub name: String,
    pub commit: String,
    pub message: Option<String>,
    pub push_to: Option<String>,
}

impl RepositoryController {
    pub(super) fn show_tag(self: &Rc<Self>, name: &str) {
        let target = self
            .snapshot()
            .tags
            .as_deref()
            .and_then(|tags| tags.iter().find(|tag| tag.name == name))
            .map(|tag| tag.target.clone());
        let Some(target) = target else {
            return;
        };
        self.select_history_commit(target);
        self.window.set_sidebar_selected_id(tag_id(name).into());
    }

    pub fn select_history_commit(self: &Rc<Self>, commit: CommitId) {
        self.select_tab(WorkspaceTab::History);
        let weak = Rc::downgrade(self);
        Timer::single_shot(REVEAL_DELAY, move || {
            if let Some(controller) = weak.upgrade() {
                controller.history.show_commit(&controller, commit);
            }
        });
    }

    pub(super) fn tag_command(
        self: &Rc<Self>,
        name: Option<&str>,
        action: TagAction<'_>,
    ) -> String {
        if action == TagAction::Create {
            self.open_create_tag(None);
            return String::new();
        }
        let Some(name) = name else {
            return String::new();
        };
        match action {
            TagAction::Create => {}
            TagAction::Checkout => self.checkout_tag(name),
            TagAction::Push(remote) => self.push_tag(name.to_owned(), remote.to_owned()),
            TagAction::Delete => self.delete_tag(name.to_owned()),
            TagAction::DeleteRemote(remote) => {
                self.delete_remote_tag(name.to_owned(), remote.to_owned());
            }
            TagAction::CopyName => {
                self.toasts.info("Tag name copied", name);
                return name.to_owned();
            }
        }
        String::new()
    }

    pub fn open_create_tag(self: &Rc<Self>, commit: Option<CommitId>) {
        let (remotes, selected) = {
            let snapshot = self.snapshot();
            let remotes = snapshot.remotes.clone().unwrap_or_default();
            let selected = default_remote(&remotes, snapshot.upstream());
            (remotes, selected)
        };
        let names: Vec<SharedString> = remotes
            .iter()
            .map(|remote| remote.name.as_str().into())
            .collect();
        let state = self.window.global::<TagDialogState>();
        state.set_commit(
            commit
                .map(|commit| commit.as_str().to_owned())
                .unwrap_or_else(|| "HEAD".to_owned())
                .into(),
        );
        state.set_remotes(ModelRc::from(Rc::new(VecModel::from(names))));
        state.set_remote_index(selected.map_or(-1, |index| i32::try_from(index).unwrap_or(0)));
        state.set_error("".into());
        self.open_dialog(RepositoryDialog::CreateTag);
    }

    pub(super) fn create_tag(self: &Rc<Self>, request: TagRequest) {
        if request.name.is_empty() || self.window.get_dialog_busy() {
            return;
        }
        self.window.set_dialog_busy(true);
        let TagRequest {
            name,
            commit,
            message,
            push_to,
        } = request;
        let created = name.clone();
        self.run_git_action_then(
            "Create tag",
            move |action| {
                let repository = action.repository();
                let commit = repository.resolve_commit(&commit)?;
                repository.create_tag(&name, &commit, message.as_deref())
            },
            move |controller, result| {
                controller.window.set_dialog_busy(false);
                match result {
                    Ok(()) => {
                        controller.close_dialog();
                        controller
                            .toasts
                            .success("Tag created", &format!("{created} was created."));
                        if let Some(remote) = push_to {
                            controller.push_tag(created, remote);
                        }
                    }
                    Err(error) => {
                        if let Some(text) = tag_error(&error) {
                            controller
                                .window
                                .global::<TagDialogState>()
                                .set_error(text.into());
                        }
                    }
                }
            },
        );
    }

    fn checkout_tag(self: &Rc<Self>, name: &str) {
        let target = self
            .snapshot()
            .tags
            .as_deref()
            .and_then(|tags| tags.iter().find(|tag| tag.name == name))
            .map(|tag| tag.target.clone());
        let Some(target) = target else {
            return;
        };
        let dirty = self
            .snapshot()
            .status
            .as_ref()
            .is_some_and(|status| !status.files.is_empty());
        let name = name.to_owned();
        let checkout = move |controller: &Rc<Self>| {
            let message = format!("HEAD is now detached at {name}.");
            controller.run_git_action_then(
                "Check out tag",
                move |action| action.repository().checkout_commit(&target),
                move |controller, result| {
                    if result.is_ok() {
                        controller.toasts.success("Tag checked out", &message);
                    }
                },
            );
        };
        if !dirty {
            checkout(self);
            return;
        }
        let confirmation = Confirmation {
            title: "Check out with local changes?".to_owned(),
            message: "The working copy has uncommitted changes. They are carried over to the detached HEAD; Git stops if any of them would be overwritten.".to_owned(),
            confirm_text: "Check out".to_owned(),
            danger: false,
        };
        self.confirm(confirmation, checkout);
    }

    fn push_tag(self: &Rc<Self>, name: String, remote: String) {
        let message = format!("{name} was pushed to {remote}.");
        self.run_git_action_then(
            "Push tag",
            move |action| {
                let _guard = action.network_guard();
                let credential = action.credential_for_remote(&remote);
                action
                    .repository()
                    .push_tag(&remote, &name, credential.as_ref())
            },
            move |controller, result| {
                if result.is_ok() {
                    controller.toasts.success("Tag pushed", &message);
                }
            },
        );
    }

    fn delete_tag(self: &Rc<Self>, name: String) {
        let confirmation = Confirmation {
            title: format!("Delete tag {name}?"),
            message: "The tag is deleted from this repository. Copies on remotes are kept."
                .to_owned(),
            confirm_text: "Delete tag".to_owned(),
            danger: true,
        };
        self.confirm(confirmation, move |controller| {
            let message = format!("{name} was deleted.");
            controller.run_git_action_then(
                "Delete tag",
                move |action| action.repository().delete_tag(&name),
                move |controller, result| {
                    if result.is_ok() {
                        controller.toasts.info("Tag deleted", &message);
                    }
                },
            );
        });
    }

    fn delete_remote_tag(self: &Rc<Self>, name: String, remote: String) {
        let confirmation = Confirmation {
            title: format!("Delete {name} from {remote}?"),
            message: format!(
                "The tag is deleted on {remote} for everyone who fetches from it. The local tag is kept."
            ),
            confirm_text: "Delete from remote".to_owned(),
            danger: true,
        };
        self.confirm(confirmation, move |controller| {
            let message = format!("{name} was deleted from {remote}.");
            controller.run_git_action_then(
                "Delete remote tag",
                move |action| {
                    let _guard = action.network_guard();
                    let credential = action.credential_for_remote(&remote);
                    action
                        .repository()
                        .delete_remote_tag(&remote, &name, credential.as_ref())
                },
                move |controller, result| {
                    if result.is_ok() {
                        controller.toasts.info("Remote tag deleted", &message);
                    }
                },
            );
        });
    }

    pub(super) fn bind_tags(self: &Rc<Self>) {
        let state = self.window.global::<TagDialogState>();
        let weak = Rc::downgrade(self);
        state.on_create(move |name, commit, annotated, message, push, remote| {
            if let Some(controller) = weak.upgrade() {
                let message = message.trim();
                controller.create_tag(TagRequest {
                    name: name.trim().to_owned(),
                    commit: commit.trim().to_owned(),
                    message: (annotated && !message.is_empty()).then(|| message.to_owned()),
                    push_to: (push && !remote.is_empty()).then(|| remote.to_string()),
                });
            }
        });
        let weak = Rc::downgrade(self);
        state.on_edited(move || {
            if let Some(controller) = weak.upgrade() {
                controller
                    .window
                    .global::<TagDialogState>()
                    .set_error("".into());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use gitrooter_git::Timestamp;

    use super::*;

    fn tag(name: &str, seconds: Option<i64>) -> Tag {
        Tag {
            name: name.to_owned(),
            target: "0123456789abcdef0123456789abcdef01234567".parse().unwrap(),
            is_annotated: false,
            message: None,
            time: seconds.map(|seconds| Timestamp {
                seconds,
                offset_seconds: 0,
            }),
        }
    }

    fn remote(name: &str) -> Remote {
        Remote {
            name: name.to_owned(),
            fetch_url: None,
            push_url: None,
        }
    }

    fn ids(items: &[MenuItem]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                MenuItem::Action { id, .. } => id.clone(),
                MenuItem::Separator => "-".to_owned(),
            })
            .collect()
    }

    #[test]
    fn tags_sort_newest_first_then_by_name() {
        let tags = [
            tag("v1.0", Some(100)),
            tag("undated", None),
            tag("v2.0", Some(300)),
            tag("B-same", Some(200)),
            tag("a-same", Some(200)),
        ];
        let names: Vec<&str> = newest_first(&tags)
            .into_iter()
            .map(|tag| tag.name.as_str())
            .collect();
        assert_eq!(names, ["v2.0", "a-same", "B-same", "v1.0", "undated"]);
    }

    #[test]
    fn tag_menus_offer_every_remote() {
        let items = tag_menu(&[remote("origin"), remote("fork")]);
        assert_eq!(
            ids(&items),
            [
                "tag.checkout",
                "-",
                "tag.push:origin",
                "tag.push:fork",
                "-",
                "tag.copy-name",
                "-",
                "tag.delete",
                "tag.delete-remote:origin",
                "tag.delete-remote:fork",
            ]
        );
        let lonely = tag_menu(&[]);
        assert!(lonely.contains(&MenuItem::disabled("tag.push:", "Push (no remotes)")));
        assert!(!ids(&lonely).iter().any(|id| id.starts_with(DELETE_REMOTE)));
    }

    #[test]
    fn actions_parse_with_their_remote() {
        assert_eq!(
            TagAction::parse("tag.push:team/origin"),
            Some(TagAction::Push("team/origin"))
        );
        assert_eq!(
            TagAction::parse("tag.delete-remote:origin"),
            Some(TagAction::DeleteRemote("origin"))
        );
        assert_eq!(TagAction::parse("tag.delete"), Some(TagAction::Delete));
        assert_eq!(TagAction::parse("tag.copy-name"), Some(TagAction::CopyName));
        assert_eq!(TagAction::parse("tag.create"), Some(TagAction::Create));
        assert_eq!(TagAction::parse("tag.checkout"), Some(TagAction::Checkout));
        assert_eq!(TagAction::parse("remote.fetch"), None);
    }

    #[test]
    fn pushes_default_to_the_upstream_remote_then_origin() {
        let remotes = [remote("fork"), remote("origin"), remote("team/up")];
        assert_eq!(default_remote(&remotes, Some("team/up/main")), Some(2));
        assert_eq!(default_remote(&remotes, Some("other/main")), Some(1));
        assert_eq!(default_remote(&remotes, None), Some(1));
        assert_eq!(default_remote(&remotes[..1], None), Some(0));
        assert_eq!(default_remote(&[], None), None);
    }

    #[test]
    fn invalid_names_and_commits_explain_themselves_inline() {
        let name = Error::InvalidRefName {
            name: "a..b".to_owned(),
        };
        let commit = Error::InvalidRevision {
            revision: "nope".to_owned(),
        };
        assert!(tag_error(&name).unwrap().contains("tag name"));
        assert!(tag_error(&commit).unwrap().contains("commit"));
        assert_eq!(tag_error(&Error::NothingToCommit), None);
    }
}
