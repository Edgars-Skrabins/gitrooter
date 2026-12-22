use std::time::{Duration, Instant};

use gitrooter_git::{CancelFlag, Error, Repository};

use crate::clone::serve_silently;
use crate::support::{TestRepo, no_progress, with_origin};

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
    repo.write_hook("pre-commit", "sleep 60\n");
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

fn with_background_hook(script: &str) -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    repo.write_hook("post-commit", script);
    repo.write("a.txt", "b\n");
    repo.git(&["add", "-A"]);
    repo
}

#[test]
fn a_program_left_running_by_a_hook_does_not_hold_up_a_commit() {
    let repo = with_background_hook("sleep 25 &\n");
    let (open, _task, _window) = cancellable(&repo.open());
    let started = Instant::now();
    open.commit("second", false, false).unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(repo.subject("HEAD"), "second");
}

#[test]
fn a_program_left_running_by_a_hook_does_not_hold_up_a_push() {
    let (repo, _origin) = with_origin();
    repo.write_hook("pre-push", "sleep 25 &\n");
    repo.commit_file("a.txt", "b\n", "second");
    let started = Instant::now();
    repo.open()
        .push("origin", "main", false, None, no_progress)
        .unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_talkative_program_left_running_does_not_hold_up_a_commit() {
    let repo = with_background_hook("(for n in $(seq 1 200); do echo $n; sleep 0.1; done) &\n");
    let started = Instant::now();
    repo.open().commit("second", false, false).unwrap();
    assert!(started.elapsed() < Duration::from_secs(15));
}

#[test]
fn everything_a_failing_hook_wrote_is_kept() {
    let repo = with_slow_hook();
    repo.write_hook(
        "pre-commit",
        "seq 1 60000 >&2\necho last words >&2\nexit 1\n",
    );
    let error = repo.open().commit("second", false, false).unwrap_err();
    let Error::GitFailed { stderr, .. } = error else {
        panic!("{error:?}");
    };
    assert!(stderr.starts_with("1\n2\n"));
    assert!(stderr.ends_with("60000\nlast words"));
}
