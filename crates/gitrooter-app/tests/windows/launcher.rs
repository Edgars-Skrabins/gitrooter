use std::fs;
use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::windows::WindowController;
use i_slint_backend_testing::ElementHandle;
use slint::LogicalSize;

use crate::driver::{App, until};

type Finished = Pin<Box<dyn Future<Output = ()>>>;

pub fn restored_folder(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let folder = app.fixture.repository();
        let moved = folder.with_extension("moved");
        let context = app.load();
        let added = context
            .registry()
            .lock()
            .unwrap()
            .add(&folder, None)
            .unwrap();
        fs::rename(&folder, &moved).unwrap();
        context.open_launcher().unwrap();
        let launcher = context.launcher().unwrap();
        launcher.window().set_size(LogicalSize::new(1100.0, 720.0));
        until("the folder is reported missing", || {
            ElementHandle::find_by_accessible_label(launcher.component(), "Locate…")
                .next()
                .is_some()
        })
        .await;
        fs::rename(&moved, &folder).unwrap();
        launcher
            .component()
            .invoke_open_repository(added.entry().id.to_string().into());
        until("the repository opens", || {
            !context.repository_windows().is_empty()
        })
        .await;
    })
}
