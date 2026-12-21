use std::io::Read;
use std::net::TcpListener;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use gitrooter_git::{CancelFlag, Error, Head, Progress, Repository};

use crate::support::{TestRepo, file_url, no_progress, with_origin};

pub fn serve_silently() -> (String, Receiver<()>, Receiver<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://127.0.0.1:{}/repo.git",
        listener.local_addr().unwrap().port()
    );
    let (connected_sender, connected) = mpsc::channel();
    let (closed_sender, closed) = mpsc::channel();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            connected_sender.send(()).ok();
            let mut buffer = [0u8; 1024];
            while matches!(stream.read(&mut buffer), Ok(read) if read > 0) {}
            closed_sender.send(()).ok();
        }
    });
    (url, connected, closed)
}

#[test]
fn clones_a_file_url_with_progress() {
    let (repo, origin) = with_origin();
    let dest = repo.sibling("clones").join("copy");
    let mut updates = Vec::new();
    let clone = Repository::clone_with_cli(repo.cli(), &origin.url(), &dest, None, |progress| {
        updates.push(progress)
    })
    .unwrap();
    let info = clone.info().unwrap();
    assert_eq!(info.head, Head::Branch("main".to_owned()));
    assert_eq!(
        std::fs::read_to_string(dest.join("a.txt")).unwrap(),
        "base\n"
    );
    assert!(
        updates
            .iter()
            .any(|progress: &Progress| progress.phase == "Receiving objects"
                && progress.percent == 100),
        "{updates:?}"
    );
}

#[test]
fn fails_to_clone_a_missing_repository() {
    let repo = TestRepo::new();
    let missing = file_url(&repo.sibling("missing.git"));
    let error = Repository::clone_with_cli(
        repo.cli(),
        &missing,
        &repo.sibling("copy"),
        None,
        no_progress,
    )
    .err()
    .unwrap();
    assert!(matches!(error, Error::GitFailed { .. }), "{error:?}");
}

#[test]
fn cancellable_clone_completes_when_not_cancelled() {
    let (repo, origin) = with_origin();
    let dest = repo.sibling("copy");
    let clone = Repository::clone_cancellable(
        repo.cli(),
        &origin.url(),
        &dest,
        None,
        &CancelFlag::new(),
        no_progress,
    )
    .unwrap();
    assert_eq!(clone.info().unwrap().head, Head::Branch("main".to_owned()));
}

#[test]
fn cancelling_kills_a_hanging_clone() {
    let repo = TestRepo::new();
    let (url, connected, closed) = serve_silently();
    let cancel = CancelFlag::new();
    let trigger = cancel.clone();
    std::thread::spawn(move || {
        connected.recv_timeout(Duration::from_secs(30)).ok();
        trigger.cancel();
    });
    let started = Instant::now();
    let error = Repository::clone_cancellable(
        repo.cli().with_env("no_proxy", "*"),
        &url,
        &repo.sibling("copy"),
        None,
        &cancel,
        no_progress,
    )
    .err()
    .unwrap();
    assert!(matches!(error, Error::Cancelled), "{error:?}");
    assert!(started.elapsed() < Duration::from_secs(30));
    assert!(closed.recv_timeout(Duration::from_secs(10)).is_ok());
}

#[test]
fn cancelled_flag_prevents_the_clone() {
    let (repo, origin) = with_origin();
    let dest = repo.sibling("copy");
    let cancel = CancelFlag::new();
    cancel.cancel();
    let error =
        Repository::clone_cancellable(repo.cli(), &origin.url(), &dest, None, &cancel, no_progress)
            .err()
            .unwrap();
    assert!(matches!(error, Error::Cancelled), "{error:?}");
    assert!(!dest.exists());
}

#[test]
fn initializes_a_repository() {
    let repo = TestRepo::new();
    let path = repo.sibling("fresh").join("nested");
    let fresh = Repository::init_with_cli(&path, repo.cli()).unwrap();
    let info = fresh.info().unwrap();
    assert!(!info.is_bare);
    let configured = repo
        .cli()
        .config_value(&path, "init.defaultBranch")
        .unwrap();
    let branch = configured.unwrap_or_else(|| "main".to_owned());
    assert_eq!(info.head, Head::Unborn(branch));
    assert!(path.join(".git").is_dir());
}
