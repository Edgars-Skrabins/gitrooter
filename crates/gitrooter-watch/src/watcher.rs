use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use file_id::FileId;
use notify::{EventKindMask, PollWatcher, RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{Config, DebounceEventResult, Debouncer, NoCache, new_debouncer_opt};

use crate::coalescer::{self, Message};
use crate::watch_paths::WatchPaths;
use crate::{ChangeSet, Error, Result};

const EVENT_SETTLE: Duration = Duration::from_millis(50);
const POLL_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BackendKind {
    Native,
    Polling,
}

enum Backend {
    Native(Debouncer<RecommendedWatcher, NoCache>),
    Polling(Debouncer<PollWatcher, NoCache>),
}

impl Backend {
    fn start(
        kind: BackendKind,
        paths: &Arc<Mutex<WatchPaths>>,
        sender: &Sender<Message>,
    ) -> notify::Result<Backend> {
        let handler = event_handler(Arc::clone(paths), sender.clone());
        let notify_config = notify::Config::default().with_event_kinds(EventKindMask::CORE);
        let config = Config::default().with_timeout(EVENT_SETTLE);
        Ok(match kind {
            BackendKind::Native => Backend::Native(new_debouncer_opt(
                config.with_notify_config(notify_config),
                handler,
                NoCache::new(),
            )?),
            BackendKind::Polling => Backend::Polling(new_debouncer_opt(
                config.with_notify_config(notify_config.with_poll_interval(POLL_INTERVAL)),
                handler,
                NoCache::new(),
            )?),
        })
    }

    fn kind(&self) -> BackendKind {
        match self {
            Backend::Native(_) => BackendKind::Native,
            Backend::Polling(_) => BackendKind::Polling,
        }
    }

    fn watch(&mut self, path: &Path) -> notify::Result<()> {
        match self {
            Backend::Native(debouncer) => debouncer.watch(path, RecursiveMode::Recursive),
            Backend::Polling(debouncer) => debouncer.watch(path, RecursiveMode::Recursive),
        }
    }

    fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        match self {
            Backend::Native(debouncer) => debouncer.unwatch(path),
            Backend::Polling(debouncer) => debouncer.unwatch(path),
        }
    }

    fn stop(self) {
        match self {
            Backend::Native(debouncer) => debouncer.stop(),
            Backend::Polling(debouncer) => debouncer.stop(),
        }
    }
}

pub struct RepositoryWatcher {
    paths: Arc<Mutex<WatchPaths>>,
    sender: Sender<Message>,
    backend: Backend,
    roots: Vec<PathBuf>,
    coalescer: Option<JoinHandle<()>>,
}

impl RepositoryWatcher {
    pub fn new(on_change: impl Fn(ChangeSet) + Send + 'static) -> Result<Self> {
        let paths = Arc::new(Mutex::new(WatchPaths::default()));
        let (sender, receiver) = mpsc::channel();
        let backend = match Backend::start(BackendKind::Native, &paths, &sender) {
            Ok(backend) => backend,
            Err(_) => Backend::start(BackendKind::Polling, &paths, &sender)
                .map_err(|source| Error::Start { source })?,
        };
        Self::assemble(paths, sender, receiver, backend, on_change)
    }

    fn assemble(
        paths: Arc<Mutex<WatchPaths>>,
        sender: Sender<Message>,
        receiver: mpsc::Receiver<Message>,
        backend: Backend,
        on_change: impl Fn(ChangeSet) + Send + 'static,
    ) -> Result<Self> {
        let coalescer = thread::Builder::new()
            .name("gitrooter-watch".to_owned())
            .spawn(move || coalescer::run(receiver, on_change))
            .map_err(|source| Error::Thread { source })?;
        Ok(RepositoryWatcher {
            paths,
            sender,
            backend,
            roots: Vec::new(),
            coalescer: Some(coalescer),
        })
    }

    pub fn watch_repository(&mut self, common_dir: &Path) -> Result<()> {
        let common_dir = canonicalize(common_dir)?;
        self.update(move |paths| paths.set_common_dir(common_dir))
    }

    pub fn watch_worktree(&mut self, work_dir: &Path, git_dir: &Path) -> Result<()> {
        let canonical_work_dir = canonicalize(work_dir)?;
        let canonical_git_dir = canonicalize(git_dir)?;
        self.update(move |paths| {
            paths.add_worktree(work_dir, canonical_work_dir, canonical_git_dir)
        })
    }

    pub fn unwatch_worktree(&mut self, work_dir: &Path) -> Result<()> {
        if !lock(&self.paths).remove_worktree(work_dir) {
            return Err(Error::NotWatched {
                path: work_dir.to_path_buf(),
            });
        }
        let roots = lock(&self.paths).roots();
        self.sync_roots(roots)
    }

    fn update(&mut self, change: impl FnOnce(&mut WatchPaths)) -> Result<()> {
        let (previous, roots) = {
            let mut paths = lock(&self.paths);
            let previous = paths.clone();
            change(&mut paths);
            (previous, paths.roots())
        };
        let result = self.sync_roots(roots);
        if result.is_err() {
            let roots = previous.roots();
            *lock(&self.paths) = previous;
            let _ = self.sync_roots(roots);
        }
        result
    }

    fn sync_roots(&mut self, roots: Vec<PathBuf>) -> Result<()> {
        for root in self.roots.iter().filter(|root| !roots.contains(root)) {
            let _ = self.backend.unwatch(root);
        }
        self.roots.retain(|root| roots.contains(root));
        for root in roots {
            if !self.roots.contains(&root) {
                self.watch_root(&root)?;
                self.roots.push(root);
            }
        }
        Ok(())
    }

    fn watch_root(&mut self, root: &Path) -> Result<()> {
        match self.backend.watch(root) {
            Err(error)
                if matches!(error.kind, notify::ErrorKind::MaxFilesWatch)
                    && self.backend.kind() == BackendKind::Native =>
            {
                self.switch_to_polling()?;
                self.backend.watch(root)
            }
            result => result,
        }
        .map_err(|source| Error::Watch {
            path: root.to_path_buf(),
            source,
        })
    }

    fn switch_to_polling(&mut self) -> Result<()> {
        let mut polling = Backend::start(BackendKind::Polling, &self.paths, &self.sender)
            .map_err(|source| Error::Start { source })?;
        for root in &self.roots {
            polling.watch(root).map_err(|source| Error::Watch {
                path: root.clone(),
                source,
            })?;
        }
        std::mem::replace(&mut self.backend, polling).stop();
        Ok(())
    }
}

impl Drop for RepositoryWatcher {
    fn drop(&mut self) {
        let _ = self.sender.send(Message::Stop);
        if let Some(coalescer) = self.coalescer.take()
            && coalescer.thread().id() != thread::current().id()
        {
            let _ = coalescer.join();
        }
    }
}

fn event_handler(
    paths: Arc<Mutex<WatchPaths>>,
    sender: Sender<Message>,
) -> impl FnMut(DebounceEventResult) + Send + 'static {
    move |result| {
        let changes = {
            let mut paths = lock(&paths);
            match result {
                Ok(events) => paths.classify(&events),
                Err(_) => paths.everything(),
            }
        };
        if !changes.is_empty() {
            let _ = sender.send(Message::Changes(changes));
        }
    }
}

fn lock(paths: &Mutex<WatchPaths>) -> MutexGuard<'_, WatchPaths> {
    paths.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn folder_id(path: &Path) -> Option<FileId> {
    file_id::get_file_id(path).ok()
}

fn canonicalize(path: &Path) -> Result<PathBuf> {
    dunce::canonicalize(path).map_err(|source| Error::Io {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::sync::mpsc::Receiver;
    use std::time::Instant;

    use tempfile::TempDir;

    use super::*;

    fn polling_watcher() -> (RepositoryWatcher, Receiver<ChangeSet>) {
        let paths = Arc::new(Mutex::new(WatchPaths::default()));
        let (sender, receiver) = mpsc::channel();
        let backend = Backend::start(BackendKind::Polling, &paths, &sender).unwrap();
        let (output, delivered) = mpsc::channel();
        let watcher =
            RepositoryWatcher::assemble(paths, sender, receiver, backend, move |changes| {
                let _ = output.send(changes);
            })
            .unwrap();
        (watcher, delivered)
    }

    #[test]
    fn polling_backend_reports_working_file_changes() {
        let dir = TempDir::new().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let status = Command::new("git")
            .args(["init", "-q", &repo.to_string_lossy()])
            .status()
            .unwrap();
        assert!(status.success());
        let (mut watcher, delivered) = polling_watcher();
        watcher.watch_repository(&repo.join(".git")).unwrap();
        watcher.watch_worktree(&repo, &repo.join(".git")).unwrap();
        thread::sleep(POLL_INTERVAL + Duration::from_millis(200));
        std::fs::write(repo.join("file.txt"), "content\n").unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let changes = delivered
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            if changes.files_changed.contains(&repo) {
                break;
            }
        }
        drop(watcher);
    }

    fn assert_send<T: Send>() {}

    #[test]
    fn watcher_is_send() {
        assert_send::<RepositoryWatcher>();
    }

    #[test]
    fn rejects_missing_paths_and_unknown_worktrees() {
        let dir = TempDir::new().unwrap();
        let mut watcher = RepositoryWatcher::new(|_| {}).unwrap();
        let missing = dir.path().join("missing");
        assert!(matches!(
            watcher.watch_repository(&missing),
            Err(Error::Io { .. })
        ));
        assert!(matches!(
            watcher.watch_worktree(&missing, &missing),
            Err(Error::Io { .. })
        ));
        assert!(matches!(
            watcher.unwatch_worktree(dir.path()),
            Err(Error::NotWatched { .. })
        ));
        assert!(watcher.roots.is_empty());
    }

    #[test]
    fn tracks_watch_roots() {
        let dir = TempDir::new().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let main = root.join("main");
        let git_dir = main.join(".git");
        let linked = root.join("linked");
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::create_dir_all(&linked).unwrap();
        let mut watcher = RepositoryWatcher::new(|_| {}).unwrap();
        watcher.watch_repository(&git_dir).unwrap();
        assert_eq!(watcher.roots, vec![git_dir.clone()]);
        watcher.watch_worktree(&main, &git_dir).unwrap();
        assert_eq!(watcher.roots, vec![main.clone()]);
        watcher.watch_worktree(&linked, &git_dir).unwrap();
        assert_eq!(watcher.roots, vec![main.clone(), linked.clone()]);
        watcher.unwatch_worktree(&main).unwrap();
        assert_eq!(watcher.roots, vec![linked.clone(), git_dir.clone()]);
        watcher.unwatch_worktree(&linked).unwrap();
        assert_eq!(watcher.roots, vec![git_dir]);
    }
}
