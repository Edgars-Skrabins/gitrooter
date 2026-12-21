use std::cell::RefCell;
use std::rc::Rc;

use slint::{ModelRc, VecModel};

use crate::model_index::count;
use crate::windows::repository::sidebar::{
    EntryKind, SidebarData, SidebarEntry, SidebarState, sidebar_entries,
};
use crate::windows::repository::sidebar_menu::SidebarMenu;
use crate::{SidebarRow, SidebarRowKind};

#[derive(Default)]
pub struct SidebarPanel {
    state: RefCell<SidebarState>,
    entries: RefCell<Vec<SidebarEntry>>,
    rows: Rc<VecModel<SidebarRow>>,
    menu: RefCell<Option<SidebarMenu>>,
}

impl SidebarPanel {
    pub fn rows(&self) -> ModelRc<SidebarRow> {
        ModelRc::from(Rc::clone(&self.rows))
    }

    pub fn filter(&self, text: &str) {
        self.state.borrow_mut().filter = text.to_owned();
    }

    pub fn toggle(&self, id: &str) {
        self.state.borrow_mut().toggle(id);
    }

    pub fn open_menu(&self, menu: Option<SidebarMenu>) {
        *self.menu.borrow_mut() = menu;
    }

    pub fn take_menu(&self) -> Option<SidebarMenu> {
        self.menu.borrow_mut().take()
    }

    pub fn show(&self, data: &SidebarData<'_>) {
        let entries = sidebar_entries(data, &self.state.borrow());
        if *self.entries.borrow() == entries {
            return;
        }
        self.rows
            .set_vec(entries.iter().map(sidebar_row).collect::<Vec<_>>());
        *self.entries.borrow_mut() = entries;
    }
}

fn sidebar_row(entry: &SidebarEntry) -> SidebarRow {
    SidebarRow {
        kind: match entry.kind {
            EntryKind::Section => SidebarRowKind::Section,
            EntryKind::View => SidebarRowKind::View,
            EntryKind::Folder => SidebarRowKind::Folder,
            EntryKind::Branch => SidebarRowKind::Branch,
            EntryKind::Remote => SidebarRowKind::Remote,
            EntryKind::RemoteBranch => SidebarRowKind::RemoteBranch,
            EntryKind::Tag => SidebarRowKind::Tag,
            EntryKind::Stash => SidebarRowKind::Stash,
            EntryKind::Placeholder => SidebarRowKind::Placeholder,
        },
        id: entry.id.clone().into(),
        text: entry.text.clone().into(),
        detail: entry.detail.clone().into(),
        badge: entry.badge.clone().into(),
        depth: count(entry.depth),
        expandable: entry.expandable,
        expanded: entry.expanded,
        current: entry.current,
        elsewhere: entry.elsewhere,
    }
}
