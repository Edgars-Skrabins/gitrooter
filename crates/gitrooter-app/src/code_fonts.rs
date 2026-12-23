use std::cell::Cell;

use slint::private_unstable_api::re_exports::WindowInner;

const CODE_FONTS: [&[u8]; 8] = [
    include_bytes!("../ui/fonts/JetBrainsMonoNL-Regular.ttf"),
    include_bytes!("../ui/fonts/JetBrainsMonoNL-Bold.ttf"),
    include_bytes!("../ui/fonts/FiraMono-Regular.ttf"),
    include_bytes!("../ui/fonts/FiraMono-Bold.ttf"),
    include_bytes!("../ui/fonts/SourceCodePro-Regular.ttf"),
    include_bytes!("../ui/fonts/SourceCodePro-Bold.ttf"),
    include_bytes!("../ui/fonts/IBMPlexMono-Regular.ttf"),
    include_bytes!("../ui/fonts/IBMPlexMono-Bold.ttf"),
];

thread_local! {
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
}

pub fn register_code_fonts(window: &slint::Window) {
    if REGISTERED.replace(true) {
        return;
    }
    let adapter = WindowInner::from_pub(window).window_adapter();
    for font in CODE_FONTS {
        if let Err(error) = adapter.renderer().register_font_from_memory(font) {
            tracing::warn!(%error, "could not load a code font");
        }
    }
}
