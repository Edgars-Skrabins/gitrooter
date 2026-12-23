use std::rc::Rc;

use gitrooter_git::{Branch, Remote, Tag};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};

use crate::windows::repository::branches::{
    BranchAction, branch_folder_menu, branch_menu, branches_header_menu,
};
use crate::windows::repository::ref_tree::{RefTarget, parse_target};
use crate::windows::repository::remotes::{RemoteAction, remote_menu, remotes_header_menu};
use crate::windows::repository::stashes::{StashAction, StashRef, stash_menu};
use crate::windows::repository::tags::{
    DELETE as DELETE_TAG, TagAction, tag_menu, tags_header_menu,
};
use crate::windows::repository::{RepositoryController, RepositorySnapshot};
use crate::{MenuEntry, RefMenuState};

pub const SECTION_BRANCHES: &str = "branches";
pub const SECTION_REMOTES: &str = "remotes";
pub const BRANCH_FOLDER_PREFIX: &str = "branches:";
pub const SECTION_TAGS: &str = "tags";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuItem {
    Action {
        id: String,
        text: String,
        danger: bool,
        disabled: bool,
    },
    Separator,
}

impl MenuItem {
    pub fn action(id: impl Into<String>, text: impl Into<String>) -> MenuItem {
        MenuItem::Action {
            id: id.into(),
            text: text.into(),
            danger: false,
            disabled: false,
        }
    }

    fn runs(&self, action: &str) -> bool {
        matches!(self, MenuItem::Action { id, disabled: false, .. } if id == action)
    }

    pub fn danger(id: impl Into<String>, text: impl Into<String>) -> MenuItem {
        MenuItem::Action {
            id: id.into(),
            text: text.into(),
            danger: true,
            disabled: false,
        }
    }

    pub fn disabled(id: impl Into<String>, text: impl Into<String>) -> MenuItem {
        MenuItem::Action {
            id: id.into(),
            text: text.into(),
            danger: false,
            disabled: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCommand<'a> {
    Branch(BranchAction),
    Stash(StashAction),
    Tag(TagAction<'a>),
    Remote(RemoteAction),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuSubject {
    Section,
    Folder(String),
    Branch(Branch),
    Stash(StashRef),
    Tag(Tag),
    Remote(Remote),
}

impl MenuSubject {
    fn capture(target: RefTarget<'_>, snapshot: &RepositorySnapshot) -> Option<MenuSubject> {
        match target {
            RefTarget::Branch(full_ref) | RefTarget::RemoteBranch(full_ref) => snapshot
                .branches
                .iter()
                .flatten()
                .find(|branch| branch.full_ref == full_ref)
                .cloned()
                .map(MenuSubject::Branch),
            RefTarget::Stash(index) => snapshot
                .stashes
                .iter()
                .flatten()
                .find(|stash| stash.index == index)
                .map(|stash| MenuSubject::Stash(StashRef::of(stash))),
            RefTarget::Tag(name) => snapshot
                .tags
                .iter()
                .flatten()
                .find(|tag| tag.name == name)
                .cloned()
                .map(MenuSubject::Tag),
            RefTarget::Remote(name) => snapshot
                .remotes
                .iter()
                .flatten()
                .find(|remote| remote.name == name)
                .cloned()
                .map(MenuSubject::Remote),
            RefTarget::Section(_) => Some(MenuSubject::Section),
            RefTarget::Folder(folder) => folder
                .strip_prefix(BRANCH_FOLDER_PREFIX)
                .map(|path| MenuSubject::Folder(path.to_owned())),
        }
    }

    fn items(&self, target: RefTarget<'_>, snapshot: &RepositorySnapshot) -> Vec<MenuItem> {
        let remotes = snapshot.remotes.as_deref().unwrap_or_default();
        match self {
            MenuSubject::Branch(branch) => {
                let head = snapshot.info.as_ref().map(|info| &info.head);
                branch_menu(branch, head, remotes)
            }
            MenuSubject::Folder(_) => branch_folder_menu(),
            _ => menu_items(target, remotes),
        }
    }
}

pub struct RefMenu {
    id: String,
    subject: MenuSubject,
}

pub fn menu_items(target: RefTarget<'_>, remotes: &[Remote]) -> Vec<MenuItem> {
    match target {
        RefTarget::Section(SECTION_BRANCHES) => branches_header_menu(),
        RefTarget::Section(SECTION_TAGS) => tags_header_menu(),
        RefTarget::Section(SECTION_REMOTES) => remotes_header_menu(),
        RefTarget::Stash(_) => stash_menu(),
        RefTarget::Tag(_) => tag_menu(remotes),
        RefTarget::Remote(_) => remote_menu(),
        _ => Vec::new(),
    }
}

pub fn route<'a>(target: RefTarget<'_>, action: &'a str) -> Option<MenuCommand<'a>> {
    match target {
        RefTarget::Section(SECTION_BRANCHES)
        | RefTarget::Branch(_)
        | RefTarget::Folder(_)
        | RefTarget::RemoteBranch(_) => BranchAction::parse(action).map(MenuCommand::Branch),
        RefTarget::Stash(_) => StashAction::parse(action).map(MenuCommand::Stash),
        RefTarget::Section(SECTION_TAGS) | RefTarget::Tag(_) => {
            TagAction::parse(action).map(MenuCommand::Tag)
        }
        RefTarget::Section(SECTION_REMOTES) | RefTarget::Remote(_) => {
            RemoteAction::parse(action).map(MenuCommand::Remote)
        }
        _ => None,
    }
}

pub fn menu_entries(items: &[MenuItem]) -> ModelRc<MenuEntry> {
    let entries: Vec<MenuEntry> = items
        .iter()
        .map(|item| match item {
            MenuItem::Action {
                id,
                text,
                danger,
                disabled,
            } => MenuEntry {
                id: id.as_str().into(),
                text: text.as_str().into(),
                icon: Image::default(),
                shortcut: ModelRc::default(),
                disabled: *disabled,
                danger: *danger,
                separator: false,
            },
            MenuItem::Separator => MenuEntry {
                separator: true,
                ..MenuEntry::default()
            },
        })
        .collect();
    ModelRc::from(Rc::new(VecModel::from(entries)) as Rc<dyn Model<Data = MenuEntry>>)
}

impl RepositoryController {
    pub(super) fn ref_add_requested(self: &Rc<Self>, id: &str) {
        match parse_target(id) {
            Some(RefTarget::Section(SECTION_BRANCHES)) => self.open_create_branch(),
            Some(RefTarget::Section(SECTION_REMOTES)) => {
                self.remote_command(None, RemoteAction::Add);
            }
            Some(RefTarget::Section(SECTION_TAGS)) => self.open_create_tag(None),
            _ => tracing::debug!(id, "nothing to add here"),
        }
    }

    pub(super) fn ref_context_requested(self: &Rc<Self>, id: &str) {
        let snapshot = self.workspace.snapshot();
        let opened = parse_target(id).and_then(|target| {
            let subject = MenuSubject::capture(target, &snapshot)?;
            let mut items = subject.items(target, &snapshot);
            if let MenuSubject::Branch(branch) = &subject
                && branch.is_local
                && let Some(pull_request) = self.pull_requests.of_branch(&branch.name)
            {
                let text = format!("Show pull request #{}", pull_request.number);
                items.insert(
                    1,
                    MenuItem::action(BranchAction::ShowPullRequest.id(), text),
                );
            }
            (!items.is_empty()).then_some((subject, items))
        });
        drop(snapshot);
        let (menu, items) = match opened {
            Some((subject, items)) => {
                let id = id.to_owned();
                (Some(RefMenu { id, subject }), items)
            }
            None => (None, Vec::new()),
        };
        self.ref_panel.open_menu(menu);
        self.workspace
            .window
            .global::<RefMenuState>()
            .set_entries(menu_entries(&items));
    }

    pub(super) fn ref_menu_activated(self: &Rc<Self>, action: &str) -> String {
        match self.ref_panel.take_menu() {
            Some(menu) => self.run_ref_action(menu, action),
            None => String::new(),
        }
    }

    pub(super) fn selected_ref_action(self: &Rc<Self>, action: &str) {
        let id = self.branches.selected_id();
        let action = match (parse_target(&id), action) {
            (Some(RefTarget::Branch(_)), "rename") => BranchAction::Rename.id(),
            (Some(RefTarget::Branch(_)), "delete") => BranchAction::Delete.id(),
            (Some(RefTarget::RemoteBranch(_)), "delete") => BranchAction::DeleteRemote.id(),
            (Some(RefTarget::Tag(_)), "delete") => DELETE_TAG,
            _ => action,
        };
        let snapshot = self.workspace.snapshot();
        let subject = parse_target(&id).and_then(|target| {
            let subject = MenuSubject::capture(target, &snapshot)?;
            subject
                .items(target, &snapshot)
                .iter()
                .any(|item| item.runs(action))
                .then_some(subject)
        });
        drop(snapshot);
        if let Some(subject) = subject {
            self.run_ref_action(RefMenu { id, subject }, action);
        }
    }

    fn run_ref_action(self: &Rc<Self>, menu: RefMenu, action: &str) -> String {
        let id = &menu.id;
        let Some(command) = parse_target(id).and_then(|target| route(target, action)) else {
            tracing::debug!(id, action, "unknown menu entry");
            return String::new();
        };
        match (command, menu.subject) {
            (MenuCommand::Branch(action), MenuSubject::Branch(branch)) => {
                self.branch_command(&branch, action);
            }
            (MenuCommand::Branch(BranchAction::Create), MenuSubject::Folder(folder)) => {
                self.open_create_folder(&folder);
            }
            (MenuCommand::Branch(BranchAction::Create), _) => self.open_create_branch(),
            (MenuCommand::Stash(action), MenuSubject::Stash(stash)) => {
                self.stashes.stash_command(Some(stash), action);
            }
            (MenuCommand::Stash(action), _) => self.stashes.stash_command(None, action),
            (MenuCommand::Tag(action), MenuSubject::Tag(tag)) => {
                return self.tag_command(Some((&tag.name, &tag.target)), action);
            }
            (MenuCommand::Tag(action), _) => return self.tag_command(None, action),
            (MenuCommand::Remote(action), MenuSubject::Remote(remote)) => {
                self.remote_command(Some(remote), action);
            }
            (MenuCommand::Remote(action), _) => self.remote_command(None, action),
            (MenuCommand::Branch(_), _) => {}
        }
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use gitrooter_git::{Stash, Timestamp};

    use crate::windows::repository::sync_target::fixtures::branch;

    use super::*;

    fn remote(name: &str) -> Remote {
        Remote {
            name: name.to_owned(),
            fetch_url: Some(format!("https://example.com/{name}.git")),
            push_url: None,
            has_own_push_url: false,
        }
    }

    #[test]
    fn menu_entries_route_to_the_action_of_their_target() {
        assert_eq!(
            route(RefTarget::Stash(3), "stash.drop"),
            Some(MenuCommand::Stash(StashAction::Drop))
        );
        for target in [RefTarget::Tag("v1"), RefTarget::Section("tags")] {
            assert_eq!(
                route(target, "tag.push:origin"),
                Some(MenuCommand::Tag(TagAction::Push("origin")))
            );
        }
        for target in [RefTarget::Remote("up"), RefTarget::Section("remotes")] {
            assert_eq!(
                route(target, "remote.rename"),
                Some(MenuCommand::Remote(RemoteAction::Rename))
            );
        }
        for target in [
            RefTarget::Branch("refs/heads/x"),
            RefTarget::RemoteBranch("refs/remotes/origin/x"),
            RefTarget::Section("branches"),
        ] {
            assert_eq!(
                route(target, "branch.delete"),
                Some(MenuCommand::Branch(BranchAction::Delete))
            );
        }
        assert_eq!(route(RefTarget::Stash(0), "tag.create"), None);
        assert_eq!(route(RefTarget::Branch("x"), "stash.pop"), None);
    }

    fn stash(index: usize, digit: char) -> Stash {
        Stash {
            index,
            message: format!("work {digit}"),
            id: digit.to_string().repeat(40).parse().unwrap(),
            branch: None,
            time: Timestamp {
                seconds: 0,
                offset_seconds: 0,
            },
        }
    }

    #[test]
    fn menus_keep_the_item_they_were_opened_for() {
        let mut snapshot = RepositorySnapshot {
            stashes: Some(vec![stash(0, 'a'), stash(1, 'b')]),
            branches: Some(vec![branch("feat", None)]),
            remotes: Some(vec![remote("origin")]),
            ..RepositorySnapshot::default()
        };
        let opened = MenuSubject::capture(RefTarget::Stash(1), &snapshot).unwrap();
        snapshot.stashes = Some(vec![stash(0, 'c'), stash(1, 'a'), stash(2, 'b')]);
        let MenuSubject::Stash(opened) = opened else {
            panic!("expected a stash");
        };
        assert_eq!(opened.id, stash(1, 'b').id);
        assert_eq!(
            MenuSubject::capture(RefTarget::Branch("refs/heads/feat"), &snapshot),
            Some(MenuSubject::Branch(branch("feat", None)))
        );
        assert_eq!(
            MenuSubject::capture(RefTarget::Remote("origin"), &snapshot),
            Some(MenuSubject::Remote(remote("origin")))
        );
        for gone in [
            RefTarget::Stash(9),
            RefTarget::Tag("v1"),
            RefTarget::Branch("refs/heads/gone"),
        ] {
            assert_eq!(MenuSubject::capture(gone, &snapshot), None);
        }
    }
}
