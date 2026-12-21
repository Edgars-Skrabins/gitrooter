use std::rc::Rc;

use gitrooter_git::{Branch, Remote, Tag};
use slint::{Image, Model, ModelRc, VecModel};

use crate::MenuEntry;
use crate::windows::repository::branches::{BranchAction, branch_menu, branches_header_menu};
use crate::windows::repository::remotes::{RemoteAction, remote_menu, remotes_header_menu};
use crate::windows::repository::sidebar::{SidebarTarget, parse_target};
use crate::windows::repository::stashes::{StashAction, StashRef, stash_menu, stashes_header_menu};
use crate::windows::repository::tags::{TagAction, tag_menu, tags_header_menu};
use crate::windows::repository::{RepositoryController, RepositorySnapshot};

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
    Branch(BranchAction),
    Stash(StashAction),
    Tag(TagAction<'a>),
    Remote(RemoteAction),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuSubject {
    Section,
    Branch(Branch),
    Stash(StashRef),
    Tag(Tag),
    Remote(Remote),
}

impl MenuSubject {
    fn capture(target: SidebarTarget<'_>, snapshot: &RepositorySnapshot) -> Option<MenuSubject> {
        match target {
            SidebarTarget::Branch(full_ref) | SidebarTarget::RemoteBranch(full_ref) => snapshot
                .branches
                .iter()
                .flatten()
                .find(|branch| branch.full_ref == full_ref)
                .cloned()
                .map(MenuSubject::Branch),
            SidebarTarget::Stash(index) => snapshot
                .stashes
                .iter()
                .flatten()
                .find(|stash| stash.index == index)
                .map(|stash| MenuSubject::Stash(StashRef::of(stash))),
            SidebarTarget::Tag(name) => snapshot
                .tags
                .iter()
                .flatten()
                .find(|tag| tag.name == name)
                .cloned()
                .map(MenuSubject::Tag),
            SidebarTarget::Remote(name) => snapshot
                .remotes
                .iter()
                .flatten()
                .find(|remote| remote.name == name)
                .cloned()
                .map(MenuSubject::Remote),
            SidebarTarget::Section(_) => Some(MenuSubject::Section),
            SidebarTarget::Folder(_) | SidebarTarget::View(_) => None,
        }
    }

    fn items(&self, target: SidebarTarget<'_>, snapshot: &RepositorySnapshot) -> Vec<MenuItem> {
        let remotes = snapshot.remotes.as_deref().unwrap_or_default();
        match self {
            MenuSubject::Branch(branch) => {
                let head = snapshot.info.as_ref().map(|info| &info.head);
                branch_menu(branch, head, remotes)
            }
            _ => menu_items(target, remotes),
        }
    }
}

pub struct SidebarMenu {
    id: String,
    subject: MenuSubject,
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

pub fn route<'a>(target: SidebarTarget<'_>, action: &'a str) -> Option<MenuCommand<'a>> {
    match target {
        SidebarTarget::Section(SECTION_BRANCHES)
        | SidebarTarget::Branch(_)
        | SidebarTarget::RemoteBranch(_) => BranchAction::parse(action).map(MenuCommand::Branch),
        SidebarTarget::Section(SECTION_STASHES) | SidebarTarget::Stash(_) => {
            StashAction::parse(action).map(MenuCommand::Stash)
        }
        SidebarTarget::Section(SECTION_TAGS) | SidebarTarget::Tag(_) => {
            TagAction::parse(action).map(MenuCommand::Tag)
        }
        SidebarTarget::Section(SECTION_REMOTES) | SidebarTarget::Remote(_) => {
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
        let snapshot = self.snapshot();
        let opened = parse_target(id).and_then(|target| {
            let subject = MenuSubject::capture(target, &snapshot)?;
            let items = subject.items(target, &snapshot);
            (!items.is_empty()).then_some((subject, items))
        });
        drop(snapshot);
        let (menu, items) = match opened {
            Some((subject, items)) => {
                let id = id.to_owned();
                (Some(SidebarMenu { id, subject }), items)
            }
            None => (None, Vec::new()),
        };
        *self.sidebar_menu.borrow_mut() = menu;
        self.window.set_sidebar_menu_entries(menu_entries(&items));
    }

    pub(super) fn sidebar_menu_activated(self: &Rc<Self>, action: &str) -> String {
        let Some(menu) = self.sidebar_menu.borrow_mut().take() else {
            return String::new();
        };
        let id = &menu.id;
        let Some(command) = parse_target(id).and_then(|target| route(target, action)) else {
            tracing::debug!(id, action, "unknown sidebar menu entry");
            return String::new();
        };
        match (command, menu.subject) {
            (MenuCommand::Branch(action), MenuSubject::Branch(branch)) => {
                self.branch_command(&branch, action);
            }
            (MenuCommand::Branch(BranchAction::Create), _) => self.open_create_branch(),
            (MenuCommand::Stash(action), MenuSubject::Stash(stash)) => {
                self.stash_command(Some(stash), action);
            }
            (MenuCommand::Stash(action), _) => self.stash_command(None, action),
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
    fn menu_entries_route_to_the_action_of_their_target() {
        for target in [SidebarTarget::Stash(3), SidebarTarget::Section("stashes")] {
            assert_eq!(
                route(target, "stash.drop"),
                Some(MenuCommand::Stash(StashAction::Drop))
            );
        }
        for target in [SidebarTarget::Tag("v1"), SidebarTarget::Section("tags")] {
            assert_eq!(
                route(target, "tag.push:origin"),
                Some(MenuCommand::Tag(TagAction::Push("origin")))
            );
        }
        for target in [
            SidebarTarget::Remote("up"),
            SidebarTarget::Section("remotes"),
        ] {
            assert_eq!(
                route(target, "remote.rename"),
                Some(MenuCommand::Remote(RemoteAction::Rename))
            );
        }
        for target in [
            SidebarTarget::Branch("refs/heads/x"),
            SidebarTarget::RemoteBranch("refs/remotes/origin/x"),
            SidebarTarget::Section("branches"),
        ] {
            assert_eq!(
                route(target, "branch.delete"),
                Some(MenuCommand::Branch(BranchAction::Delete))
            );
        }
        assert_eq!(route(SidebarTarget::Stash(0), "tag.create"), None);
        assert_eq!(route(SidebarTarget::Branch("x"), "stash.pop"), None);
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
        let opened = MenuSubject::capture(SidebarTarget::Stash(1), &snapshot).unwrap();
        snapshot.stashes = Some(vec![stash(0, 'c'), stash(1, 'a'), stash(2, 'b')]);
        let MenuSubject::Stash(opened) = opened else {
            panic!("expected a stash");
        };
        assert_eq!(opened.id, stash(1, 'b').id);
        assert_eq!(
            MenuSubject::capture(SidebarTarget::Branch("refs/heads/feat"), &snapshot),
            Some(MenuSubject::Branch(branch("feat", None)))
        );
        assert_eq!(
            MenuSubject::capture(SidebarTarget::Remote("origin"), &snapshot),
            Some(MenuSubject::Remote(remote("origin")))
        );
        for gone in [
            SidebarTarget::Stash(9),
            SidebarTarget::Tag("v1"),
            SidebarTarget::Branch("refs/heads/gone"),
        ] {
            assert_eq!(MenuSubject::capture(gone, &snapshot), None);
        }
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
