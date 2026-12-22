mod bindings;
mod blame;
mod blame_rows;
mod history;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use gitrooter_git::{CommitId, FileCommit};
use gitrooter_watch::ChangeSet;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::requests::Requests;
use crate::windows::repository::diff_panes::{DiffEvent, DiffPane};
use crate::windows::repository::files::blame_rows::BlameRows;
use crate::windows::repository::watching::canonical;
use crate::windows::repository::{RepositoryController, RepositoryView};
use crate::{FileCommitItem, FileViewMode, FileViewState};

const LIST_SPLITTER: &str = "file.commits";
const FIRST_COMMITS: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTarget {
    pub folder: PathBuf,
    pub revision: Option<CommitId>,
    pub path: String,
}

impl FileTarget {
    pub fn working_copy(folder: &Path, path: String) -> FileTarget {
        FileTarget {
            folder: folder.to_path_buf(),
            revision: None,
            path,
        }
    }

    fn version(&self) -> String {
        self.revision.as_ref().map_or_else(
            || "Working copy".to_owned(),
            |revision| format!("At {}", revision.short()),
        )
    }

    fn is_changed_by(&self, paths: &[PathBuf]) -> bool {
        let folder = canonical(&self.folder);
        self.revision.is_none() && paths.contains(&folder)
    }
}

struct Visit {
    target: FileTarget,
    mode: FileViewMode,
    blame_scroll: f32,
}

pub struct FilesView {
    controller: Weak<RepositoryController>,
    diff: Rc<DiffPane>,
    target: RefCell<Option<FileTarget>>,
    earlier: RefCell<Vec<Visit>>,
    commits: RefCell<Vec<FileCommit>>,
    commit_rows: Rc<VecModel<FileCommitItem>>,
    selected: RefCell<Option<CommitId>>,
    wanted: RefCell<Option<CommitId>>,
    limit: Cell<usize>,
    history_loaded: Cell<bool>,
    history_requests: Requests,
    diff_requests: Requests,
    blame_rows: Rc<BlameRows>,
    blame_scroll: Cell<f32>,
    blame_loaded: Cell<bool>,
    blame_running: Cell<bool>,
    blame_again: Cell<bool>,
    blame_requests: Requests,
}

impl FilesView {
    pub fn new(controller: Weak<RepositoryController>, diff: Rc<DiffPane>) -> FilesView {
        FilesView {
            controller,
            diff,
            target: RefCell::new(None),
            earlier: RefCell::new(Vec::new()),
            commits: RefCell::new(Vec::new()),
            commit_rows: Rc::new(VecModel::default()),
            selected: RefCell::new(None),
            wanted: RefCell::new(None),
            limit: Cell::new(FIRST_COMMITS),
            history_loaded: Cell::new(false),
            history_requests: Requests::default(),
            diff_requests: Requests::default(),
            blame_rows: Rc::new(BlameRows::default()),
            blame_scroll: Cell::new(0.0),
            blame_loaded: Cell::new(false),
            blame_running: Cell::new(false),
            blame_again: Cell::new(false),
            blame_requests: Requests::default(),
        }
    }

    fn target(&self) -> Option<FileTarget> {
        self.target.borrow().clone()
    }

    fn ui<T>(&self, apply: impl FnOnce(&FileViewState) -> T) -> Option<T> {
        let controller = self.controller.upgrade()?;
        Some(apply(
            &controller.workspace.window.global::<FileViewState>(),
        ))
    }

    fn mode(&self) -> FileViewMode {
        self.ui(|ui| ui.get_mode()).unwrap_or(FileViewMode::History)
    }

    fn open(&self, target: FileTarget, mode: FileViewMode) {
        let (directory, name) = target
            .path
            .rsplit_once('/')
            .unwrap_or(("", target.path.as_str()));
        self.ui(|ui| {
            ui.set_name(name.into());
            ui.set_directory(directory.into());
            ui.set_version(target.version().into());
            ui.set_mode(mode);
        });
        *self.target.borrow_mut() = Some(target);
        self.reset();
        self.load_shown();
    }

    fn reset(&self) {
        *self.selected.borrow_mut() = None;
        *self.wanted.borrow_mut() = None;
        self.limit.set(FIRST_COMMITS);
        self.clear_history();
        self.clear_blame();
    }

    fn load_shown(&self) {
        match self.mode() {
            FileViewMode::History if !self.history_loaded.get() => self.load_history(),
            FileViewMode::Blame if !self.blame_loaded.get() => self.load_blame(),
            _ => {}
        }
    }

    fn select_mode(&self, mode: FileViewMode) {
        self.ui(|ui| ui.set_mode(mode));
        self.load_shown();
    }

    fn visit(&self, target: FileTarget, mode: FileViewMode) {
        let blame_scroll = self.current_blame_scroll();
        if let Some(current) = self.target() {
            self.earlier.borrow_mut().push(Visit {
                target: current,
                mode: self.mode(),
                blame_scroll,
            });
        }
        self.blame_scroll.set(blame_scroll);
        self.open(target, mode);
    }

    fn go_back(&self) -> bool {
        let earlier = self.earlier.borrow_mut().pop();
        let Some(Visit {
            target,
            mode,
            blame_scroll,
        }) = earlier
        else {
            return false;
        };
        self.blame_scroll.set(blame_scroll);
        self.open(target, mode);
        true
    }

    fn close(&self) {
        *self.target.borrow_mut() = None;
        self.blame_scroll.set(0.0);
        self.earlier.borrow_mut().clear();
        self.reset();
    }

    fn open_externally(&self) {
        if let (Some(controller), Some(target)) = (self.controller.upgrade(), self.target()) {
            controller
                .workspace
                .open_diff_file(&target.folder, Some(target.path));
        }
    }
}

impl RepositoryView for FilesView {
    fn start(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let ui = controller.workspace.window.global::<FileViewState>();
        ui.set_commits(ModelRc::from(Rc::clone(&self.commit_rows)));
        ui.set_lines(ModelRc::from(Rc::clone(&self.blame_rows)));
        if let Some(width) = controller
            .workspace
            .window_state()
            .splitter_positions
            .get(LIST_SPLITTER)
        {
            ui.set_list_width(*width);
        }
        self.bind(&controller);
    }

    fn on_change(&self, changes: &ChangeSet) {
        let Some(target) = self.target() else {
            return;
        };
        if target.revision.is_some() {
            return;
        }
        if changes.refs_changed && self.history_loaded.get() {
            self.load_history();
        }
        let edited = target.is_changed_by(&changes.files_changed)
            || target.is_changed_by(&changes.index_changed);
        if (changes.refs_changed || edited) && self.blame_loaded.get() {
            self.load_blame();
        }
    }

    fn on_diff(&self, event: DiffEvent) {
        match event {
            DiffEvent::OptionsChanged => self.load_diff(),
            DiffEvent::OpenFile(_) => self.open_externally(),
            _ => {}
        }
    }
}

impl RepositoryController {
    pub(super) fn show_file(&self, target: FileTarget, mode: FileViewMode) {
        self.files.close();
        self.files.open(target, mode);
        self.workspace.window.set_file_shown(true);
    }

    pub(super) fn show_diff_file_history(
        &self,
        folder: &Path,
        revision: Option<CommitId>,
        path: Option<String>,
    ) {
        if let Some(path) = path {
            let target = FileTarget {
                revision,
                ..FileTarget::working_copy(folder, path)
            };
            self.show_file(target, FileViewMode::History);
        }
    }

    pub(super) fn close_file(&self) -> bool {
        if !self.workspace.window.get_file_shown() {
            return false;
        }
        self.workspace.window.set_file_shown(false);
        self.files.close();
        true
    }
}
