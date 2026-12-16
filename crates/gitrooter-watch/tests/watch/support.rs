use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use gitrooter_watch::{ChangeSet, RepositoryWatcher};
use tempfile::TempDir;

const DELIVERY_TIMEOUT: Duration = Duration::from_secs(3);
const QUIET_PERIOD: Duration = Duration::from_millis(1500);

pub struct TestRepo {
    dir: TempDir,
    pub path: PathBuf,
}

impl TestRepo {
    pub fn new() -> TestRepo {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("repo");
        std::fs::create_dir_all(&path).unwrap();
        let repo = TestRepo { dir, path };
        repo.git(&["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("user.name", "Test User"),
            ("user.email", "test@example.com"),
            ("core.autocrlf", "false"),
            ("commit.gpgsign", "false"),
            ("gc.auto", "0"),
        ] {
            repo.git(&["config", key, value]);
        }
        repo
    }

    pub fn git_dir(&self) -> PathBuf {
        self.path.join(".git")
    }

    pub fn sibling(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub fn git(&self, args: &[&str]) -> String {
        self.git_in(&self.path, args)
    }

    pub fn git_in(&self, dir: &Path, args: &[&str]) -> String {
        let output = self.command(dir, args).output().unwrap();
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    pub fn git_allow_failure(&self, args: &[&str]) {
        self.command(&self.path, args).output().unwrap();
    }

    fn command(&self, dir: &Path, args: &[&str]) -> Command {
        let mut command = Command::new("git");
        command
            .current_dir(dir)
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                self.dir.path().join("global.gitconfig"),
            )
            .env("GIT_EDITOR", "true")
            .env("GIT_MERGE_AUTOEDIT", "no")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE");
        command
    }

    pub fn write(&self, path: &str, contents: &str) {
        write_file(&self.path.join(path), contents);
    }

    pub fn commit_file(&self, path: &str, contents: &str, message: &str) {
        self.write(path, contents);
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    pub fn add_worktree(&self, name: &str, args: &[&str]) -> PathBuf {
        let path = self.sibling(name);
        let path_text = path.to_string_lossy().into_owned();
        let mut full = vec!["worktree", "add", "-q"];
        full.extend_from_slice(args);
        full.push(&path_text);
        self.git(&full);
        path
    }

    pub fn linked_git_dir(&self, name: &str) -> PathBuf {
        self.git_dir().join("worktrees").join(name)
    }
}

pub fn write_file(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

pub struct Changes {
    receiver: Receiver<ChangeSet>,
}

pub fn start_watcher() -> (RepositoryWatcher, Changes) {
    let (sender, receiver) = mpsc::channel();
    let watcher = RepositoryWatcher::new(move |changes| {
        let _ = sender.send(changes);
    })
    .unwrap();
    (watcher, Changes { receiver })
}

pub fn watch_main(repo: &TestRepo) -> (RepositoryWatcher, Changes) {
    let (mut watcher, changes) = start_watcher();
    watcher.watch_repository(&repo.git_dir()).unwrap();
    watcher.watch_worktree(&repo.path, &repo.git_dir()).unwrap();
    changes.settle();
    (watcher, changes)
}

impl Changes {
    pub fn settle(&self) {
        while self.receiver.recv_timeout(QUIET_PERIOD).is_ok() {}
    }

    pub fn wait_for(&self, description: &str, expected: impl Fn(&ChangeSet) -> bool) -> ChangeSet {
        let deadline = Instant::now() + DELIVERY_TIMEOUT;
        let mut seen = ChangeSet::default();
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.receiver.recv_timeout(remaining) {
                Ok(changes) => {
                    merge(&mut seen, changes);
                    if expected(&seen) {
                        return seen;
                    }
                }
                Err(_) => panic!("{description} not reported within 3 s, saw {seen:?}"),
            }
        }
    }

    pub fn next(&self) -> ChangeSet {
        self.receiver
            .recv_timeout(DELIVERY_TIMEOUT)
            .expect("no change set within 3 s")
    }

    pub fn assert_quiet(&self) {
        match self.receiver.recv_timeout(QUIET_PERIOD) {
            Ok(changes) => panic!("unexpected change set {changes:?}"),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => panic!("watcher stopped"),
        }
    }

    pub fn assert_disconnected(&self) {
        assert!(matches!(
            self.receiver.recv_timeout(DELIVERY_TIMEOUT),
            Err(RecvTimeoutError::Disconnected)
        ));
    }
}

fn merge(seen: &mut ChangeSet, changes: ChangeSet) {
    seen.refs_changed |= changes.refs_changed;
    seen.worktrees_changed |= changes.worktrees_changed;
    for (target, source) in [
        (&mut seen.index_changed, changes.index_changed),
        (&mut seen.files_changed, changes.files_changed),
        (&mut seen.operation_changed, changes.operation_changed),
    ] {
        for path in source {
            if !target.contains(&path) {
                target.push(path);
            }
        }
    }
}
