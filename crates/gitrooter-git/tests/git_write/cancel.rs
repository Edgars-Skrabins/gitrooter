use std::time::{Duration, Instant};

use gitrooter_git::{CancelFlag, Error, Repository};

use crate::clone::serve_silently;
use crate::support::{TestRepo, no_progress};

const PROMPTLY: Duration = Duration::from_secs(20);

fn cancel_later(flag: &CancelFlag) -> std::thread::JoinHandle<()> {
    let flag = flag.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        flag.cancel();
    })
}

fn with_slow_hook() -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let hooks = repo.git(&["config", "core.hooksPath"]);
    let hook = std::path::Path::new(&hooks).join("pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nsleep 60\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    repo.write("a.txt", "b\n");
    repo.git(&["add", "-A"]);
    repo
}

fn cancellable(repo: &Repository) -> (Repository, CancelFlag, CancelFlag) {
    let (task, window) = (CancelFlag::new(), CancelFlag::new());
    let open = repo.cancelled_by(task.clone(), task.or(&window));
    (open, task, window)
}

#[test]
fn cancelling_stops_a_hanging_commit() {
    let repo = with_slow_hook();
    let head = repo.head();
    let (open, task, _window) = cancellable(&repo.open());
    let canceller = cancel_later(&task);
    let started = Instant::now();
    let error = open.commit("second", false, false).unwrap_err();
    canceller.join().unwrap();
    assert!(
        matches!(error, Error::Cancelled | Error::CancelledWithLock { .. }),
        "{error:?}"
    );
    assert!(started.elapsed() < PROMPTLY);
    assert_eq!(repo.head(), head);
    let error = open.stage_all().unwrap_err();
    assert!(matches!(error, Error::Cancelled), "{error:?}");
}

#[test]
fn a_lock_left_by_a_cancelled_command_is_reported() {
    let repo = with_slow_hook();
    let (open, task, _window) = cancellable(&repo.open());
    let lock = repo.path.join(".git/index.lock");
    let writer = {
        let (task, lock) = (task.clone(), lock.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            std::fs::write(lock, "").unwrap();
            task.cancel();
        })
    };
    let error = open.commit("second", false, false).unwrap_err();
    writer.join().unwrap();
    assert!(
        matches!(&error, Error::CancelledWithLock { path } if path.ends_with("index.lock")),
        "{error:?}"
    );
}

#[test]
fn closing_the_window_stops_transfers_but_not_local_commands() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let (url, connected, _closed) = serve_silently();
    repo.git(&["remote", "add", "origin", &url]);
    let (open, _task, window) = cancellable(&repo.open());
    let closer = {
        let window = window.clone();
        std::thread::spawn(move || {
            connected.recv_timeout(PROMPTLY).unwrap();
            window.cancel();
        })
    };
    let started = Instant::now();
    let error = open
        .fetch(Some("origin"), false, None, no_progress)
        .unwrap_err();
    closer.join().unwrap();
    assert!(matches!(error, Error::Cancelled), "{error:?}");
    assert!(started.elapsed() < PROMPTLY);
    repo.write("a.txt", "b\n");
    open.stage_all().unwrap();
    assert_eq!(repo.staged("a.txt"), "b");
}

#[test]
fn an_uncancellable_copy_ignores_the_flag() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let (open, task, _window) = cancellable(&repo.open());
    task.cancel();
    assert!(matches!(open.stage_all(), Err(Error::Cancelled)));
    open.uncancellable().stage_all().unwrap();
}

#[test]
fn background_commands_never_ask_for_credentials() {
    let repo = TestRepo::new();
    let silent = repo.open().without_prompts();
    let command = silent.cli().command(&repo.path);
    for (key, expected) in [("GCM_INTERACTIVE", "never"), ("GIT_TERMINAL_PROMPT", "0")] {
        let value = command
            .get_envs()
            .filter(|(name, _)| *name == key)
            .find_map(|(_, value)| value)
            .unwrap();
        assert_eq!(value, expected, "{key}");
    }
}
