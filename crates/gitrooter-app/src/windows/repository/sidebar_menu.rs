use std::rc::Rc;

use gitrooter_git::Remote;
use slint::{Image, Model, ModelRc, VecModel};

use crate::MenuEntry;
use crate::windows::repository::RepositoryController;
use crate::windows::repository::branches::{BranchAction, branch_menu, branches_header_menu};
use crate::windows::repository::remotes::{RemoteAction, remote_menu, remotes_header_menu};
use crate::windows::repository::sidebar::{SidebarTarget, parse_target};
use crate::windows::repository::stashes::{StashAction, stash_menu, stashes_header_menu};
use crate::windows::repository::tags::{TagAction, tag_menu, tags_header_menu};

pub const SECTION_BRANCHES: &str = "branches";
pub const SECTION_REMOTES: &str = "remotes";
pub const SECTION_TAGS: &str = "tags";
pub const SECTION_STASHES: &str = "stashes";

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
    Branch(Option<&'a str>, BranchAction),
    Stash(Option<usize>, StashAction),
    Tag(Option<&'a str>, TagAction<'a>),
    Remote(Option<&'a str>, RemoteAction),
}

pub fn menu_items(target: SidebarTarget<'_>, remotes: &[Remote]) -> Vec<MenuItem> {
    match target {
        SidebarTarget::Section(SECTION_BRANCHES) => branches_header_menu(),
        SidebarTarget::Section(SECTION_STASHES) => stashes_header_menu(),
        SidebarTarget::Section(SECTION_TAGS) => tags_header_menu(),
        SidebarTarget::Section(SECTION_REMOTES) => remotes_header_menu(),
        SidebarTarget::Stash(_) => stash_menu(),
        SidebarTarget::Tag(_) => tag_menu(remotes),
        SidebarTarget::Remote(_) => remote_menu(),
        _ => Vec::new(),
    }
}

pub fn route<'a>(target: SidebarTarget<'a>, action: &'a str) -> Option<MenuCommand<'a>> {
    match target {
        SidebarTarget::Section(SECTION_BRANCHES) => {
            BranchAction::parse(action).map(|action| MenuCommand::Branch(None, action))
        }
        SidebarTarget::Branch(full_ref) | SidebarTarget::RemoteBranch(full_ref) => {
            BranchAction::parse(action).map(|action| MenuCommand::Branch(Some(full_ref), action))
        }
        SidebarTarget::Section(SECTION_STASHES) => {
            StashAction::parse(action).map(|action| MenuCommand::Stash(None, action))
        }
        SidebarTarget::Section(SECTION_TAGS) => {
            TagAction::parse(action).map(|action| MenuCommand::Tag(None, action))
        }
        SidebarTarget::Section(SECTION_REMOTES) => {
            RemoteAction::parse(action).map(|action| MenuCommand::Remote(None, action))
        }
        SidebarTarget::Stash(index) => {
            StashAction::parse(action).map(|action| MenuCommand::Stash(Some(index), action))
        }
        SidebarTarget::Tag(name) => {
            TagAction::parse(action).map(|action| MenuCommand::Tag(Some(name), action))
        }
        SidebarTarget::Remote(name) => {
            RemoteAction::parse(action).map(|action| MenuCommand::Remote(Some(name), action))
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
    pub(super) fn sidebar_add_requested(self: &Rc<Self>, id: &str) {
        match parse_target(id) {
            Some(SidebarTarget::Section(SECTION_BRANCHES)) => self.open_create_branch(),
            Some(SidebarTarget::Section(SECTION_REMOTES)) => {
                self.remote_command(None, RemoteAction::Add);
            }
            Some(SidebarTarget::Section(SECTION_TAGS)) => self.open_create_tag(None),
            Some(SidebarTarget::Section(SECTION_STASHES)) => self.open_stash(),
            _ => tracing::debug!(id, "nothing to add here"),
        }
    }

    pub(super) fn sidebar_context_requested(self: &Rc<Self>, id: &str) {
        let items = match parse_target(id) {
            Some(SidebarTarget::Branch(full_ref) | SidebarTarget::RemoteBranch(full_ref)) => {
                let snapshot = self.snapshot();
                self.branch_by_ref(full_ref)
                    .map_or_else(Vec::new, |branch| {
                        branch_menu(
                            &branch,
                            snapshot.info.as_ref().map(|info| &info.head),
                            snapshot.remotes.as_deref().unwrap_or_default(),
                        )
                    })
            }
            Some(target) => {
                let snapshot = self.snapshot();
                menu_items(target, snapshot.remotes.as_deref().unwrap_or_default())
            }
            None => Vec::new(),
        };
        *self.sidebar_menu.borrow_mut() = (!items.is_empty()).then(|| id.to_owned());
        self.window.set_sidebar_menu_entries(menu_entries(&items));
    }

    pub(super) fn sidebar_menu_activated(self: &Rc<Self>, action: &str) -> String {
        let Some(target) = self.sidebar_menu.borrow_mut().take() else {
            return String::new();
        };
        let Some(command) = parse_target(&target).and_then(|target| route(target, action)) else {
            tracing::debug!(target, action, "unknown sidebar menu entry");
            return String::new();
        };
        match command {
            MenuCommand::Branch(full_ref, action) => {
                self.branch_command(full_ref, action);
                String::new()
            }
            MenuCommand::Stash(index, action) => {
                let stash = index.and_then(|index| self.stash_ref(index));
                self.stash_command(stash, action);
                String::new()
            }
            MenuCommand::Tag(name, action) => self.tag_command(name, action),
            MenuCommand::Remote(name, action) => {
                self.remote_command(name, action);
                String::new()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(name: &str) -> Remote {
        Remote {
            name: name.to_owned(),
            fetch_url: Some(format!("https://example.com/{name}.git")),
            push_url: None,
        }
    }

    fn ids(items: &[MenuItem]) -> Vec<&str> {
        items
            .iter()
            .map(|item| match item {
                MenuItem::Action { id, .. } => id.as_str(),
                MenuItem::Separator => "-",
            })
            .collect()
    }

    #[test]
    fn each_sidebar_target_gets_its_own_menu() {
        let remotes = [remote("origin")];
        assert_eq!(
            ids(&menu_items(SidebarTarget::Stash(2), &remotes)),
            [
                "stash.apply",
                "stash.pop",
                "stash.branch",
                "-",
                "stash.drop"
            ]
        );
        assert_eq!(
            ids(&menu_items(SidebarTarget::Section("tags"), &remotes)),
            ["tag.create"]
        );
        assert_eq!(
            ids(&menu_items(SidebarTarget::Section("remotes"), &remotes)),
            ["remote.add"]
        );
        assert_eq!(
            ids(&menu_items(SidebarTarget::Section("stashes"), &remotes)),
            ["stash.push"]
        );
        assert_eq!(
            ids(&menu_items(SidebarTarget::Remote("origin"), &remotes)),
            [
                "remote.fetch",
                "-",
                "remote.edit",
                "remote.rename",
                "-",
                "remote.remove"
            ]
        );
        assert_eq!(
            ids(&menu_items(SidebarTarget::Section("branches"), &remotes)),
            ["branch.create"]
        );
        assert!(menu_items(SidebarTarget::Branch("refs/heads/main"), &remotes).is_empty());
    }

    #[test]
    fn menu_entries_route_back_to_their_target() {
        assert_eq!(
            route(SidebarTarget::Stash(3), "stash.drop"),
            Some(MenuCommand::Stash(Some(3), StashAction::Drop))
        );
        assert_eq!(
            route(SidebarTarget::Section("stashes"), "stash.push"),
            Some(MenuCommand::Stash(None, StashAction::Push))
        );
        assert_eq!(
            route(SidebarTarget::Tag("v1"), "tag.push:origin"),
            Some(MenuCommand::Tag(Some("v1"), TagAction::Push("origin")))
        );
        assert_eq!(
            route(SidebarTarget::Section("tags"), "tag.create"),
            Some(MenuCommand::Tag(None, TagAction::Create))
        );
        assert_eq!(
            route(SidebarTarget::Remote("up"), "remote.rename"),
            Some(MenuCommand::Remote(Some("up"), RemoteAction::Rename))
        );
        assert_eq!(
            route(SidebarTarget::Section("remotes"), "remote.add"),
            Some(MenuCommand::Remote(None, RemoteAction::Add))
        );
        assert_eq!(
            route(SidebarTarget::Branch("refs/heads/x"), "branch.delete"),
            Some(MenuCommand::Branch(
                Some("refs/heads/x"),
                BranchAction::Delete
            ))
        );
        assert_eq!(
            route(SidebarTarget::Section("branches"), "branch.create"),
            Some(MenuCommand::Branch(None, BranchAction::Create))
        );
        assert_eq!(route(SidebarTarget::Stash(0), "tag.create"), None);
        assert_eq!(route(SidebarTarget::Branch("x"), "stash.pop"), None);
    }

    #[test]
    fn entries_keep_danger_and_disabled_flags() {
        let items = [
            MenuItem::action("a", "A"),
            MenuItem::Separator,
            MenuItem::danger("b", "B"),
            MenuItem::disabled("c", "C"),
        ];
        let entries = menu_entries(&items);
        assert_eq!(entries.row_count(), 4);
        assert!(entries.row_data(1).unwrap().separator);
        assert!(entries.row_data(2).unwrap().danger);
        assert!(entries.row_data(3).unwrap().disabled);
        assert_eq!(entries.row_data(0).unwrap().id, "a");
    }
}
