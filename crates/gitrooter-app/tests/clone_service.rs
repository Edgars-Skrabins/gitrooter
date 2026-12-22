use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gitrooter_app::{CloneError, CloneRequest, CloneService, CloneSource};
use gitrooter_git::{CancelFlag, Error, GitCli, Progress};
use gitrooter_github::{RemoteRepository, SecretToken};
use gitrooter_store::{RepositoryRegistry, StorePaths};
use tempfile::TempDir;

struct Fixture {
    dir: TempDir,
    paths: StorePaths,
    registry: Arc<Mutex<RepositoryRegistry>>,
}

impl Fixture {
    fn new() -> Fixture {
        let dir = TempDir::new().unwrap();
        let paths = StorePaths::new(dir.path().join("config"), dir.path().join("data"));
        let registry = RepositoryRegistry::load(&paths).unwrap().value;
        Fixture {
            dir,
            paths,
            registry: Arc::new(Mutex::new(registry)),
        }
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("clones")
    }

    fn cli(&self) -> GitCli {
        GitCli::locate()
            .unwrap()
            .with_env(
                "GIT_CONFIG_GLOBAL",
                self.dir.path().join("global.gitconfig"),
            )
            .with_env("GIT_CONFIG_NOSYSTEM", "1")
            .with_env("no_proxy", "*")
    }

    fn service(&self) -> CloneService {
        CloneService::new(self.cli(), Arc::clone(&self.registry))
    }

    fn origin(&self) -> String {
        let work = self.dir.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        self.git(&work, &["init", "-q", "-b", "main"]);
        std::fs::write(work.join("a.txt"), "base\n").unwrap();
        self.git(&work, &["add", "-A"]);
        self.commit(&work, "base");
        let origin = self.dir.path().join("origin.git");
        self.git(
            self.dir.path(),
            &["clone", "-q", "--bare", "work", "origin.git"],
        );
        file_url(&origin)
    }

    fn commit(&self, dir: &Path, message: &str) {
        self.git(
            dir,
            &[
                "-c",
                "user.name=Test User",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "-m",
                message,
            ],
        );
    }

    fn git(&self, dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                self.dir.path().join("global.gitconfig"),
            )
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn request(&self, source: CloneSource) -> CloneRequest {
        CloneRequest {
            source,
            destination_root: self.root(),
            token: None,
        }
    }

    fn registered(&self) -> Vec<(PathBuf, Option<String>)> {
        RepositoryRegistry::load(&self.paths)
            .unwrap()
            .value
            .list()
            .into_iter()
            .map(|entry| (entry.path.clone(), entry.remote_url.clone()))
            .collect()
    }
}

fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    }
}

fn canonical(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap()
}

fn remote(name: &str, https_url: &str) -> RemoteRepository {
    RemoteRepository {
        full_name: format!("octocat/{name}"),
        owner_login: "octocat".to_string(),
        name: name.to_string(),
        description: None,
        is_private: false,
        is_fork: false,
        default_branch: "main".to_string(),
        https_url: https_url.to_string(),
        ssh_url: format!("git@github.com:octocat/{name}.git"),
        pushed_at: None,
        language: None,
        stargazers: 0,
    }
}

fn no_progress(_: Progress) {}

fn serve_silently() -> (String, Receiver<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://127.0.0.1:{}/hanging.git",
        listener.local_addr().unwrap().port()
    );
    let (connected_sender, connected) = mpsc::channel();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            connected_sender.send(()).ok();
            let mut buffer = [0u8; 1024];
            while matches!(stream.read(&mut buffer), Ok(read) if read > 0) {}
        }
    });
    (url, connected)
}

#[tokio::test]
async fn clones_a_url_registers_it_and_reports_progress() {
    let fixture = Fixture::new();
    let url = fixture.origin();
    let (sender, updates) = mpsc::channel();

    let entry = fixture
        .service()
        .clone_repository(
            fixture.request(CloneSource::Url(url.clone())),
            CancelFlag::new(),
            move |progress| {
                sender.send(progress).ok();
            },
        )
        .await
        .unwrap()
        .entry;

    let destination = fixture.root().join("origin");
    assert_eq!(entry.path, canonical(&destination));
    assert_eq!(entry.display_name, "origin");
    assert_eq!(entry.remote_url.as_deref(), Some(url.as_str()));
    assert_eq!(
        std::fs::read_to_string(destination.join("a.txt")).unwrap(),
        "base\n"
    );
    assert_eq!(fixture.registered(), [(entry.path.clone(), Some(url))]);
    let updates: Vec<Progress> = updates.try_iter().collect();
    assert!(
        updates
            .iter()
            .any(|progress| progress.phase == "Receiving objects" && progress.percent == 100),
        "{updates:?}"
    );
}

#[tokio::test]
async fn a_missing_submodule_does_not_lose_the_clone() {
    let fixture = Fixture::new();
    let url = fixture.origin();
    let work = fixture.dir.path().join("work");
    std::fs::write(
        work.join(".gitmodules"),
        "[submodule \"part\"]\n\tpath = part\n\turl = ../missing.git\n",
    )
    .unwrap();
    fixture.git(&work, &["add", "-A"]);
    let entry = format!("160000,{},part", "1".repeat(40));
    fixture.git(&work, &["update-index", "--add", "--cacheinfo", &entry]);
    fixture.commit(&work, "added a submodule");
    fixture.git(&work, &["push", "-q", "../origin.git", "main"]);

    let cloned = fixture
        .service()
        .clone_repository(
            fixture.request(CloneSource::Url(url)),
            CancelFlag::new(),
            no_progress,
        )
        .await
        .unwrap();

    assert_eq!(cloned.failed_submodules.len(), 1);
    assert_eq!(cloned.failed_submodules[0].path, "part");
    assert!(cloned.entry.path.join("a.txt").is_file());
    assert_eq!(fixture.registered().len(), 1);
}

#[tokio::test]
async fn existing_folders_get_a_numeric_suffix() {
    let fixture = Fixture::new();
    let url = fixture.origin();
    std::fs::create_dir_all(fixture.root().join("origin")).unwrap();
    std::fs::write(fixture.root().join("origin").join("keep.txt"), "mine").unwrap();
    std::fs::create_dir_all(fixture.root().join("origin-2")).unwrap();
    let service = fixture.service();

    let entry = service
        .clone_repository(
            fixture.request(CloneSource::Url(url.clone())),
            CancelFlag::new(),
            no_progress,
        )
        .await
        .unwrap()
        .entry;

    assert_eq!(entry.path, canonical(&fixture.root().join("origin-3")));
    assert!(fixture.root().join("origin-3").join("a.txt").is_file());
    assert_eq!(
        std::fs::read_to_string(fixture.root().join("origin").join("keep.txt")).unwrap(),
        "mine"
    );
    assert!(
        std::fs::read_dir(fixture.root().join("origin-2"))
            .unwrap()
            .next()
            .is_none()
    );

    let again = service
        .clone_repository(
            fixture.request(CloneSource::Url(url)),
            CancelFlag::new(),
            no_progress,
        )
        .await
        .unwrap()
        .entry;

    assert_eq!(again.path, canonical(&fixture.root().join("origin-4")));
    assert_eq!(fixture.registered().len(), 2);
}

#[tokio::test]
async fn remote_repositories_clone_into_their_name_without_a_credential() {
    let fixture = Fixture::new();
    let url = fixture.origin();
    let request = CloneRequest {
        source: CloneSource::Remote(remote("hello-world", &url)),
        destination_root: fixture.root(),
        token: Some(SecretToken::new("gho_secret".to_string())),
    };

    let entry = fixture
        .service()
        .clone_repository(request, CancelFlag::new(), no_progress)
        .await
        .unwrap()
        .entry;

    assert_eq!(entry.path, canonical(&fixture.root().join("hello-world")));
    assert_eq!(entry.remote_url.as_deref(), Some(url.as_str()));
}

#[tokio::test]
async fn github_https_urls_are_given_the_token_through_askpass() {
    let fixture = Fixture::new();
    let request = CloneRequest {
        source: CloneSource::Remote(remote(
            "hello-world",
            "https://github.com/octocat/hello-world.git",
        )),
        destination_root: fixture.root(),
        token: Some(SecretToken::new("gho_secret".to_string())),
    };

    let error = fixture
        .service()
        .clone_repository(request, CancelFlag::new(), no_progress)
        .await
        .unwrap_err();

    assert!(
        matches!(error, CloneError::Git(Error::AskpassNotConfigured)),
        "{error:?}"
    );
    assert!(!fixture.root().join("hello-world").exists());
    assert!(fixture.registered().is_empty());
}

#[tokio::test]
async fn failed_clone_removes_the_folder_and_registers_nothing() {
    let fixture = Fixture::new();
    let missing = file_url(&fixture.dir.path().join("missing.git"));

    let error = fixture
        .service()
        .clone_repository(
            fixture.request(CloneSource::Url(missing)),
            CancelFlag::new(),
            no_progress,
        )
        .await
        .unwrap_err();

    assert!(matches!(error, CloneError::Git(_)), "{error:?}");
    assert!(!fixture.root().join("missing").exists());
    assert!(fixture.registered().is_empty());
}

#[tokio::test]
async fn cancelling_kills_git_and_removes_the_partial_folder() {
    let fixture = Fixture::new();
    let (url, connected) = serve_silently();
    let destination = fixture.root().join("hanging");
    let cancel = CancelFlag::new();
    let trigger = cancel.clone();
    let watched = destination.clone();
    let existed = std::thread::spawn(move || {
        connected.recv_timeout(Duration::from_secs(30)).ok();
        let existed = watched.exists();
        trigger.cancel();
        existed
    });

    let error = fixture
        .service()
        .clone_repository(fixture.request(CloneSource::Url(url)), cancel, no_progress)
        .await
        .unwrap_err();

    assert!(matches!(error, CloneError::Cancelled), "{error:?}");
    assert!(existed.join().unwrap());
    assert!(!destination.exists());
    assert!(fixture.registered().is_empty());
}

#[tokio::test]
async fn invalid_urls_are_rejected() {
    let fixture = Fixture::new();

    let error = fixture
        .service()
        .clone_repository(
            fixture.request(CloneSource::Url("   ".to_string())),
            CancelFlag::new(),
            no_progress,
        )
        .await
        .unwrap_err();

    assert!(matches!(error, CloneError::InvalidUrl(_)), "{error:?}");
    assert!(!fixture.root().exists());
}

#[tokio::test]
async fn concurrent_clones_of_the_same_name_get_their_own_folders() {
    let fixture = Fixture::new();
    let url = fixture.origin();
    let (one, two) = (fixture.service(), fixture.service());
    for _ in 0..4 {
        let first = one.clone_repository(
            fixture.request(CloneSource::Url(url.clone())),
            CancelFlag::new(),
            no_progress,
        );
        let second = two.clone_repository(
            fixture.request(CloneSource::Url(url.clone())),
            CancelFlag::new(),
            no_progress,
        );
        let (first, second) = tokio::join!(first, second);
        let (first, second) = (first.unwrap().entry, second.unwrap().entry);
        assert_ne!(first.path, second.path);
        assert!(first.path.join("a.txt").is_file());
        assert!(second.path.join("a.txt").is_file());
    }
    assert_eq!(fixture.registered().len(), 8);
}
