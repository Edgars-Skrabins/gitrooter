use std::cell::{Cell, RefCell};
use std::rc::Rc;

use slint::private_unstable_api::re_exports::{ItemTreeRc, WindowInner};
use slint::{ComponentHandle, ModelRc, VecModel};
use uuid::Uuid;

use crate::model_index::count;
use crate::windows::WindowController;
use crate::windows::repository::RepositoryController;
use crate::{RepositoryTabRow, RepositoryTabsState};

struct OpenTab {
    controller: Rc<RepositoryController>,
    root: ItemTreeRc,
}

#[derive(Default)]
pub struct TabWindow {
    tabs: RefCell<Vec<OpenTab>>,
    selected: Cell<usize>,
    focused: Cell<bool>,
    rows: Rc<VecModel<RepositoryTabRow>>,
}

impl TabWindow {
    pub fn push(&self, controller: Rc<RepositoryController>) {
        let root = WindowInner::from_pub(controller.window()).component();
        let state = controller.component().global::<RepositoryTabsState>();
        state.set_shown(self.tabs.borrow().is_empty());
        state.set_tabs(ModelRc::from(Rc::clone(&self.rows)));
        self.tabs.borrow_mut().push(OpenTab { controller, root });
        self.refresh();
    }

    pub fn len(&self) -> usize {
        self.tabs.borrow().len()
    }

    pub fn selected(&self) -> Option<Rc<RepositoryController>> {
        self.controllers().get(self.selected.get()).cloned()
    }

    pub fn controllers(&self) -> Vec<Rc<RepositoryController>> {
        self.tabs
            .borrow()
            .iter()
            .map(|tab| Rc::clone(&tab.controller))
            .collect()
    }

    pub fn position(&self, id: Uuid) -> Option<usize> {
        self.tabs
            .borrow()
            .iter()
            .position(|tab| tab.controller.id() == id)
    }

    pub fn select(&self, position: usize) {
        let Some((controller, root)) = self
            .tabs
            .borrow()
            .get(position)
            .map(|tab| (Rc::clone(&tab.controller), tab.root.clone()))
        else {
            return;
        };
        self.selected.set(position);
        for (index, tab) in self.controllers().iter().enumerate() {
            let state = tab.component().global::<RepositoryTabsState>();
            state.set_selected(count(position));
            if index != position {
                state.set_shown(false);
                tab.focus_changed(false);
            }
        }
        let window = controller.window();
        WindowInner::from_pub(window).set_component(&root);
        if window.is_visible()
            && let Err(error) = window.show()
        {
            tracing::warn!(%error, "could not show the tab");
        }
        controller
            .component()
            .global::<RepositoryTabsState>()
            .set_shown(true);
        controller.focus_changed(self.focused.get());
    }

    pub fn step(&self, delta: i32) {
        let length = self.len();
        if length < 2 {
            return;
        }
        let selected = self.selected.get();
        self.select(if delta > 0 {
            (selected + 1) % length
        } else {
            (selected + length - 1) % length
        });
    }

    pub fn remove(&self, id: Uuid) -> Option<Rc<RepositoryController>> {
        let position = self.position(id)?;
        let selected = self.selected.get();
        if position == selected && self.len() > 1 {
            self.select(if position + 1 < self.len() {
                position + 1
            } else {
                position - 1
            });
        }
        let removed = self.tabs.borrow_mut().remove(position);
        if position < self.selected.get() {
            self.selected.set(self.selected.get() - 1);
        }
        self.refresh();
        Some(removed.controller)
    }

    pub fn focus_changed(&self, focused: bool) {
        self.focused.set(focused);
        if let Some(controller) = self.selected() {
            controller.focus_changed(focused);
        }
    }

    pub fn refresh(&self) {
        let rows: Vec<RepositoryTabRow> = self
            .controllers()
            .iter()
            .map(|controller| controller.tab_row())
            .collect();
        self.rows.set_vec(rows);
        for controller in self.controllers() {
            controller
                .component()
                .global::<RepositoryTabsState>()
                .set_selected(count(self.selected.get()));
        }
    }
}
