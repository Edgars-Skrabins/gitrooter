use std::rc::{Rc, Weak};

use gitrooter_git::Result;

use crate::windows::repository::Workspace;

pub fn handler0<V: 'static, R: Default>(
    view: &Weak<V>,
    action: impl Fn(&Rc<V>) -> R + 'static,
) -> impl FnMut() -> R + 'static {
    let view = view.clone();
    move || view.upgrade().map(|view| action(&view)).unwrap_or_default()
}

pub fn handler1<V: 'static, A, R: Default>(
    view: &Weak<V>,
    action: impl Fn(&Rc<V>, A) -> R + 'static,
) -> impl FnMut(A) -> R + 'static {
    let view = view.clone();
    move |first| {
        view.upgrade()
            .map(|view| action(&view, first))
            .unwrap_or_default()
    }
}

pub fn handler2<V: 'static, A, B, R: Default>(
    view: &Weak<V>,
    action: impl Fn(&Rc<V>, A, B) -> R + 'static,
) -> impl FnMut(A, B) -> R + 'static {
    let view = view.clone();
    move |first, second| {
        view.upgrade()
            .map(|view| action(&view, first, second))
            .unwrap_or_default()
    }
}

pub fn handler3<V: 'static, A, B, C, R: Default>(
    view: &Weak<V>,
    action: impl Fn(&Rc<V>, A, B, C) -> R + 'static,
) -> impl FnMut(A, B, C) -> R + 'static {
    let view = view.clone();
    move |first, second, third| {
        view.upgrade()
            .map(|view| action(&view, first, second, third))
            .unwrap_or_default()
    }
}

pub fn confirmed<V: 'static>(
    view: &Weak<V>,
    action: impl FnOnce(&V) + 'static,
) -> impl FnOnce(&Rc<Workspace>) + 'static {
    let view = view.clone();
    move |_| {
        if let Some(view) = view.upgrade() {
            action(&view);
        }
    }
}

pub fn finished<V: 'static, T>(
    view: &Weak<V>,
    action: impl FnOnce(&V, Result<T>) + 'static,
) -> impl FnOnce(&Rc<Workspace>, Result<T>) + 'static {
    let view = view.clone();
    move |_, result| {
        if let Some(view) = view.upgrade() {
            action(&view, result);
        }
    }
}
