use std::rc::Weak;

pub fn handler0<V: 'static, R: Default>(
    view: &Weak<V>,
    action: impl Fn(&V) -> R + 'static,
) -> impl FnMut() -> R + 'static {
    let view = view.clone();
    move || view.upgrade().map(|view| action(&view)).unwrap_or_default()
}

pub fn handler1<V: 'static, A, R: Default>(
    view: &Weak<V>,
    action: impl Fn(&V, A) -> R + 'static,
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
    action: impl Fn(&V, A, B) -> R + 'static,
) -> impl FnMut(A, B) -> R + 'static {
    let view = view.clone();
    move |first, second| {
        view.upgrade()
            .map(|view| action(&view, first, second))
            .unwrap_or_default()
    }
}
