use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::process::Command as Process;
use std::rc::Rc;

use gitrooter_store::StorePaths;
use slint::{ComponentHandle, Model};
use tempfile::TempDir;
use tokio::runtime::{Builder, Runtime};

use crate::accounts::load_without_accounts;
use crate::app_context::{AppContext, open_and_register};
use crate::windows::repository::diff_panes::DiffPanes;
use crate::windows::repository::files::FileTarget;
use crate::windows::repository::snapshot::load;
use crate::windows::repository::{
    ChangesView, Command, HistoryView, ReloadKind, RepositoryView, Workspace,
};
use crate::{ChangesViewState, DiffPaneId, FileViewMode, HistoryViewState, WorkspaceTab};

struct Opened {
    workspace: Rc<Workspace>,
    commands: Rc<RefCell<Vec<Command>>>,
    _context: Rc<AppContext>,
    _runtime: Runtime,
    _dir: TempDir,
}

impl Opened {
    fn new() -> Opened {
        i_slint_backend_testing::init_no_event_loop();
        let dir = TempDir::new().unwrap();
        let folder = dir.path().join("repo");
        fs::create_dir_all(&folder).unwrap();
        git(&folder, &["init", "-q", "-b", "main"]);
        fs::write(folder.join("notes.txt"), "first\n").unwrap();
        fs::write(folder.join("ready.txt"), "first\n").unwrap();
        git(&folder, &["add", "ready.txt"]);
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let store = StorePaths::new(dir.path().join("config"), dir.path().join("data"));
        let context = load_without_accounts(store, runtime.handle().clone()).unwrap();
        let opened = open_and_register(context.registry(), context.git(), &folder).unwrap();
        let workspace = Workspace::new(&context, opened, None).unwrap();
        let commands = Rc::new(RefCell::new(Vec::new()));
        workspace.on_command({
            let commands = Rc::clone(&commands);
            move |command| commands.borrow_mut().push(command)
        });
        Opened {
            workspace,
            commands,
            _context: context,
            _runtime: runtime,
            _dir: dir,
        }
    }

    fn reload(&self, view: &dyn RepositoryView, kind: ReloadKind) {
        let loaded = load(&self.workspace.repository, kind).unwrap();
        self.workspace.snapshot.borrow_mut().apply(loaded);
        view.on_reloaded(kind);
    }

    fn changes(&self) -> Rc<ChangesView> {
        let view = ChangesView::new(&self.workspace, DiffPanes::new().get(DiffPaneId::Changes));
        view.start();
        self.reload(&*view, ReloadKind::Status);
        view
    }
}

fn git(folder: &Path, args: &[&str]) {
    let status = Process::new("git")
        .args(args)
        .current_dir(folder)
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn changes_are_listed_without_a_window_controller() {
    let opened = Opened::new();
    let _view = opened.changes();
    let ui = opened.workspace.window.global::<ChangesViewState>();
    let names = |rows: slint::ModelRc<crate::ChangesRow>| -> Vec<String> {
        rows.iter().map(|row| row.key.into()).collect()
    };
    assert_eq!(names(ui.get_unstaged_rows()), ["notes.txt"]);
    assert_eq!(names(ui.get_staged_rows()), ["ready.txt"]);
    assert_eq!(ui.get_selected_key(), "notes.txt");
    assert!(!ui.get_can_commit());
    ui.set_summary("add the notes".into());
    ui.invoke_summary_edited("add the notes".into());
    assert!(ui.get_can_commit());
    assert_eq!(
        opened.workspace.window_state().commit_message.summary,
        "add the notes"
    );
    assert!(opened.commands.borrow().is_empty());
}

#[test]
fn changes_ask_for_the_history_of_a_file() {
    let opened = Opened::new();
    let _view = opened.changes();
    let ui = opened.workspace.window.global::<ChangesViewState>();
    ui.invoke_file_action("history".into());
    let target = FileTarget::working_copy(&opened.workspace.work_dir(), "notes.txt".to_owned());
    assert_eq!(
        *opened.commands.borrow(),
        [Command::ShowFile {
            target,
            mode: FileViewMode::History,
        }]
    );
}

#[test]
fn history_asks_for_the_changes_tab() {
    let opened = Opened::new();
    let view = HistoryView::new(&opened.workspace, DiffPanes::new().get(DiffPaneId::History));
    view.start();
    let ui = opened.workspace.window.global::<HistoryViewState>();
    ui.invoke_uncommitted_opened();
    assert_eq!(
        *opened.commands.borrow(),
        [Command::SelectTab(WorkspaceTab::Changes)]
    );
}
