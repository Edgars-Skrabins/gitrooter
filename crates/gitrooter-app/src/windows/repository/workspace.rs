use std::cell::{OnceCell, Ref, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use gitrooter_git::{CancelFlag, CommitId, HeadState, Repository, RepositoryPaths};
use gitrooter_store::{RepositoryEntry, RepositoryPreferences, Settings, WindowState};
use slint::ComponentHandle;
use tokio::runtime::Handle;
use tokio::task::JoinError;

use crate::accounts::Accounts;
use crate::app_context::{AppContext, OpenedRepository};
use crate::code_fonts::register_code_fonts;
use crate::tasks::{spawn_result, spawn_then};
use crate::theme::apply_theme;
use crate::windows::repository::action_queue::ActionQueue;
use crate::windows::repository::auto_fetch::NetworkLock;
use crate::windows::repository::files::FileTarget;
use crate::windows::repository::reload::{ReloadKind, ReloadSet};
use crate::windows::repository::tasks::BackgroundTasks;
use crate::windows::repository::{CheckoutTarget, RepositorySnapshot, StartPoint};
use crate::windows::settings::wire_settings;
use crate::windows::toasts::Toasts;
use crate::{FileViewMode, RepositoryDialog, RepositoryWindow, WorkspaceTab};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmation {
    pub title: String,
    pub message: String,
    pub confirm_text: String,
    pub danger: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Reload(ReloadSet),
    SelectTab(WorkspaceTab),
    AskIdentity(String),
    ShowFile {
        target: FileTarget,
        mode: FileViewMode,
    },
    Ref(RefCommand),
    PushBranch(Option<String>),
    ShowCommit(CommitId),
    ShowPullRequest(u64),
    ShowWorktree(PathBuf),
    PullRequestsChanged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefCommand {
    Checkout(CheckoutTarget),
    CheckoutRemote(String),
    CreateBranch(StartPoint),
    CreateTag(CommitId),
    Merge(String),
    Rebase(String),
    Push(String),
    DeleteBranch(String),
    DeleteFromRemote { branch: String, tip: CommitId },
    DeleteTag { name: String, target: CommitId },
    PushTag { name: String, remote: String },
}

type Confirmed = Box<dyn FnOnce(&Rc<Workspace>)>;
type CommandHandler = Box<dyn Fn(Command)>;

pub struct Workspace {
    context: Weak<AppContext>,
    pub(super) runtime: Handle,
    pub(super) accounts: Arc<Accounts>,
    pub(super) entry: RepositoryEntry,
    pub(super) name: RefCell<String>,
    pub(super) preferences: RefCell<RepositoryPreferences>,
    pub(super) window: RepositoryWindow,
    pub(super) repository: Arc<Repository>,
    pub(super) paths: RepositoryPaths,
    pub(super) toasts: Rc<Toasts>,
    pub(super) tasks: BackgroundTasks,
    pub(super) network: NetworkLock,
    pub(super) actions: ActionQueue,
    pub(super) closing: CancelFlag,
    pub(super) snapshot: RefCell<RepositorySnapshot>,
    confirmed: RefCell<Option<Confirmed>>,
    commands: OnceCell<CommandHandler>,
}

impl Workspace {
    pub fn new(
        context: &Rc<AppContext>,
        opened: OpenedRepository,
        existing: Option<&slint::Window>,
    ) -> anyhow::Result<Rc<Self>> {
        let OpenedRepository {
            entry,
            repository,
            paths,
        } = opened;
        let window = match existing {
            Some(existing) => RepositoryWindow::new_with_existing_window(existing)?,
            None => RepositoryWindow::new()?,
        };
        register_code_fonts(window.window());
        apply_theme(&window, context.theme());
        window.set_repository_name(entry.display_name.clone().into());
        window.set_repository_path(entry.path.display().to_string().into());
        window.set_window_title(entry.display_name.clone().into());
        let toasts = Toasts::new();
        window.set_toasts(toasts.model());
        wire_settings(&window, context, &toasts);
        Ok(Rc::new(Self {
            context: Rc::downgrade(context),
            runtime: context.runtime().clone(),
            accounts: Arc::clone(context.accounts()),
            name: RefCell::new(entry.display_name.clone()),
            preferences: RefCell::new(entry.preferences.clone()),
            entry,
            window,
            repository: Arc::new(repository),
            paths,
            toasts,
            tasks: BackgroundTasks::default(),
            network: NetworkLock::default(),
            actions: ActionQueue::default(),
            closing: CancelFlag::new(),
            snapshot: RefCell::new(RepositorySnapshot::default()),
            confirmed: RefCell::new(None),
            commands: OnceCell::new(),
        }))
    }

    pub fn on_command(&self, handler: impl Fn(Command) + 'static) {
        if self.commands.set(Box::new(handler)).is_err() {
            tracing::error!("the commands of this window are handled already");
        }
    }

    pub fn request(&self, command: Command) {
        match self.commands.get() {
            Some(handler) => handler(command),
            None => tracing::debug!(?command, "nothing handles commands yet"),
        }
    }

    pub fn reload(&self, kind: ReloadKind) {
        self.request(Command::Reload(ReloadSet::from_iter([kind])));
    }

    pub fn select_tab(&self, tab: WorkspaceTab) {
        self.request(Command::SelectTab(tab));
    }

    pub fn snapshot(&self) -> Ref<'_, RepositorySnapshot> {
        self.snapshot.borrow()
    }

    pub fn context(&self) -> Option<Rc<AppContext>> {
        self.context.upgrade()
    }

    pub fn settings(&self) -> Settings {
        let mut settings = self
            .context()
            .map(|context| context.settings())
            .unwrap_or_default();
        self.preferences.borrow().apply(&mut settings);
        settings
    }

    pub fn window_state(&self) -> WindowState {
        self.context()
            .map(|context| context.window_states().get(self.entry.id))
            .unwrap_or_default()
    }

    pub fn update_window_state(&self, change: impl FnOnce(&mut WindowState)) {
        if let Some(context) = self.context() {
            context.window_states().update(self.entry.id, change);
        }
    }

    pub fn save_view_choice(&self, key: &str, chosen: bool) {
        self.update_window_state(|state| state.set_view_choice(key, chosen));
    }

    pub fn splitter(&self, key: &str) -> Option<f32> {
        self.window_state().splitter_positions.get(key).copied()
    }

    pub fn save_splitter(&self, key: &str, position: f32) {
        self.update_window_state(|state| {
            state.splitter_positions.insert(key.to_owned(), position);
        });
    }

    pub fn work_dir(&self) -> PathBuf {
        self.snapshot()
            .info
            .as_ref()
            .and_then(|info| info.work_dir.clone())
            .unwrap_or_else(|| self.entry.path.clone())
    }

    pub fn expected_head(&self) -> Option<HeadState> {
        let head = self.snapshot().head_state();
        if head.is_none() {
            self.toasts.info(
                "Still loading",
                "The current branch is being read. Try again in a moment.",
            );
        }
        head
    }

    pub fn spawn<T, W, A>(&self, work: W, apply: A)
    where
        T: Send + 'static,
        W: FnOnce() -> T + Send + 'static,
        A: FnOnce(T) + 'static,
    {
        spawn_then(&self.runtime, work, apply);
    }

    pub fn spawn_result<T, W, F>(&self, work: W, finish: F)
    where
        T: Send + 'static,
        W: FnOnce() -> T + Send + 'static,
        F: FnOnce(Result<T, JoinError>) + 'static,
    {
        spawn_result(&self.runtime, work, finish);
    }

    pub fn confirm(
        self: &Rc<Self>,
        confirmation: Confirmation,
        confirmed: impl FnOnce(&Rc<Self>) + 'static,
    ) {
        if self.settings().confirm_destructive {
            self.ask(confirmation, confirmed);
        } else {
            confirmed(self);
        }
    }

    pub fn ask(&self, confirmation: Confirmation, confirmed: impl FnOnce(&Rc<Self>) + 'static) {
        self.window.set_confirm_title(confirmation.title.into());
        self.window.set_confirm_message(confirmation.message.into());
        self.window
            .set_confirm_text(confirmation.confirm_text.into());
        self.window.set_confirm_danger(confirmation.danger);
        *self.confirmed.borrow_mut() = Some(Box::new(confirmed));
        self.window.set_dialog(RepositoryDialog::Confirm);
    }

    pub(super) fn confirm_accepted(self: &Rc<Self>) {
        let confirmed = self.confirmed.borrow_mut().take();
        self.close_dialog();
        if let Some(confirmed) = confirmed {
            confirmed(self);
        }
    }

    pub(super) fn dialog_cancelled(&self) {
        if self.window.get_dialog_busy() {
            return;
        }
        self.confirmed.borrow_mut().take();
        self.close_dialog();
    }

    pub(super) fn open_dialog(&self, dialog: RepositoryDialog) {
        self.window.set_dialog_busy(false);
        self.window.set_dialog(dialog);
    }

    pub(super) fn close_dialog(&self) {
        self.window.set_dialog(RepositoryDialog::None);
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.closing.cancel();
    }
}
