use std::cell::RefCell;
use std::rc::Rc;

use slint::{ModelRc, VecModel};

use crate::model_index::count;
use crate::windows::repository::ref_menu::RefMenu;
use crate::windows::repository::ref_tree::{
    EntryKind, RefEntry, RefTreeData, RefTreeState, ref_entries,
};
use crate::{RefRow, RefRowKind};

#[derive(Default)]
pub struct RefPanel {
    state: RefCell<RefTreeState>,
    entries: RefCell<Vec<RefEntry>>,
    rows: Rc<VecModel<RefRow>>,
    menu: RefCell<Option<RefMenu>>,
}

impl RefPanel {
    pub fn rows(&self) -> ModelRc<RefRow> {
        ModelRc::from(Rc::clone(&self.rows))
    }

    pub fn filter(&self, text: &str) {
        self.state.borrow_mut().filter = text.to_owned();
    }

    pub fn toggle(&self, id: &str) {
        self.state.borrow_mut().toggle(id);
    }

    pub fn open_menu(&self, menu: Option<RefMenu>) {
        *self.menu.borrow_mut() = menu;
    }

    pub fn take_menu(&self) -> Option<RefMenu> {
        self.menu.borrow_mut().take()
    }

    pub fn show(&self, data: &RefTreeData<'_>) {
        let entries = ref_entries(data, &self.state.borrow());
        if *self.entries.borrow() == entries {
            return;
        }
        self.rows
            .set_vec(entries.iter().map(ref_row).collect::<Vec<_>>());
        *self.entries.borrow_mut() = entries;
    }
}

fn ref_row(entry: &RefEntry) -> RefRow {
    RefRow {
        kind: match entry.kind {
            EntryKind::Section => RefRowKind::Section,
            EntryKind::Folder => RefRowKind::Folder,
            EntryKind::Branch => RefRowKind::Branch,
            EntryKind::Remote => RefRowKind::Remote,
            EntryKind::RemoteBranch => RefRowKind::RemoteBranch,
            EntryKind::Tag => RefRowKind::Tag,
            EntryKind::Placeholder => RefRowKind::Placeholder,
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
