use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use gitrooter_git::{Error, HttpsCredential, Repository};

use crate::support::{TestRepo, no_progress};

pub const EXPECTED_AUTHORIZATION: &str = "Basic b2N0b2NhdDpzZWNyZXQtdG9rZW4=";
const HELPER_AUTHORIZATION: &str = "Basic aGVscGVyLXVzZXI6aGVscGVyLXBhc3M=";
const HELPER_SCRIPT: &str = "!f() { echo username=helper-user; echo password=helper-pass; }; f";

pub fn helper() -> PathBuf {
    let name = format!("askpass{}", std::env::consts::EXE_SUFFIX);
    let test_binary = std::env::current_exe().unwrap();
    test_binary
        .ancestors()
        .map(|dir| dir.join("examples").join(&name))
        .find(|path| path.is_file())
        .unwrap_or_else(|| {
            panic!(
                "the askpass example is missing, build it with cargo test or cargo build --examples"
            )
        })
}

pub struct Server {
    pub url: String,
    pub host: String,
    requests: Receiver<Option<String>>,
}

impl Server {
    pub fn authorizations(&self) -> Vec<Option<String>> {
        self.requests.try_iter().collect()
    }
}

pub fn serve_unauthorized() -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let host = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    let url = format!("http://{host}/repo.git");
    let (sender, requests) = channel();
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            let Ok((stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            };
            stream.set_nonblocking(false).unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut authorization = None;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("authorization")
                {
                    authorization = Some(value.trim().to_owned());
                }
            }
            let finished = authorization.is_some();
            if sender.send(authorization).is_err() {
                break;
            }
            let mut stream = stream;
            stream
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"test\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
            if finished {
                break;
            }
        }
    });
    Server {
        url,
        host,
        requests,
    }
}

fn fetch_with(credential: &HttpsCredential, server: &Server) -> Error {
    let repo = TestRepo::new();
    let cli = repo.cli().with_askpass(helper());
    let open = Repository::open_with_cli(&repo.path, cli).unwrap();
    open.fetch(Some(&server.url), false, Some(credential), no_progress)
        .unwrap_err()
}

#[test]
fn answers_prompts_only_for_the_allowed_host() {
    let ask = |prompt: &str, host: &str| {
        Command::new(helper())
            .args(["--askpass", prompt])
            .env("GITROOTER_ASKPASS_USERNAME", "octocat")
            .env("GITROOTER_ASKPASS_HOST", host)
            .output()
            .unwrap()
    };
    let output = ask("Password for 'https://octocat@github.com': ", "github.com");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "secret-token"
    );
    let output = ask("Username for 'https://github.com': ", "github.com");
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "octocat");
    for (prompt, host) in [
        (
            "Password for 'https://octocat@evil.example': ",
            "github.com",
        ),
        ("Password for 'http://octocat@github.com': ", "github.com"),
        ("Password for 'https://octocat@github.com': ", ""),
        ("Something else? ", "github.com"),
    ] {
        let output = ask(prompt, host);
        assert!(!output.status.success(), "{prompt}");
        assert!(output.stdout.is_empty(), "{prompt}");
    }
}

#[test]
fn sends_the_credential_to_the_allowed_test_server() {
    let server = serve_unauthorized();
    let credential = HttpsCredential::for_plain_http_test_server("octocat", &server.host);
    let error = fetch_with(&credential, &server);
    assert!(matches!(error, Error::AuthenticationFailed), "{error:?}");
    assert_eq!(
        server.authorizations().last().cloned().flatten().as_deref(),
        Some(EXPECTED_AUTHORIZATION)
    );
}

#[test]
fn withholds_the_credential_from_other_hosts_and_plain_http() {
    for host in ["github.com".to_owned(), String::new()] {
        let server = serve_unauthorized();
        let credential = HttpsCredential::new("octocat", &host);
        let error = fetch_with(&credential, &server);
        assert!(matches!(error, Error::AuthenticationFailed), "{error:?}");
        assert!(server.authorizations().iter().all(Option::is_none));
    }
    let server = serve_unauthorized();
    let credential = HttpsCredential::new("octocat", &server.host);
    let error = fetch_with(&credential, &server);
    assert!(matches!(error, Error::AuthenticationFailed), "{error:?}");
    assert!(server.authorizations().iter().all(Option::is_none));
}

fn fetch_with_helper(credential: &HttpsCredential, server: &Server) -> Error {
    let repo = TestRepo::new();
    repo.git(&["config", "credential.helper", HELPER_SCRIPT]);
    let cli = repo.cli().with_askpass(helper());
    let open = Repository::open_with_cli(&repo.path, cli).unwrap();
    open.fetch(Some(&server.url), false, Some(credential), no_progress)
        .unwrap_err()
}

#[test]
fn other_hosts_keep_the_configured_credential_helper() {
    let server = serve_unauthorized();
    let credential = HttpsCredential::new("octocat", "github.com");
    let error = fetch_with_helper(&credential, &server);
    assert!(matches!(error, Error::AuthenticationFailed), "{error:?}");
    assert_eq!(
        server.authorizations().last().cloned().flatten().as_deref(),
        Some(HELPER_AUTHORIZATION)
    );
}

#[test]
fn the_credential_host_bypasses_the_configured_credential_helper() {
    let server = serve_unauthorized();
    let credential = HttpsCredential::for_plain_http_test_server("octocat", &server.host);
    let error = fetch_with_helper(&credential, &server);
    assert!(matches!(error, Error::AuthenticationFailed), "{error:?}");
    assert_eq!(
        server.authorizations().last().cloned().flatten().as_deref(),
        Some(EXPECTED_AUTHORIZATION)
    );
}

#[test]
fn hooks_do_not_find_the_token_in_their_environment() {
    let origin = TestRepo::bare();
    let repo = TestRepo::cloned_from(&origin);
    repo.commit_file("a.txt", "a\n", "first");
    record_the_environment(&repo);
    let cli = repo.cli().with_askpass(helper());
    let open = Repository::open_with_cli(&repo.path, cli).unwrap();
    let credential = HttpsCredential::new("octocat", "github.com");
    open.push("origin", "main", false, Some(&credential), no_progress)
        .unwrap();
    let environment = repo.read(".git/hook-environment");
    assert!(environment.contains("GITROOTER_ASKPASS_HOST=github.com"));
    assert!(!environment.contains("secret-token"), "{environment}");
}

#[test]
fn the_chosen_ssh_key_gives_way_to_the_users_own_command() {
    let origin = TestRepo::bare();
    let repo = TestRepo::cloned_from(&origin);
    repo.commit_file("a.txt", "a\n", "first");
    record_the_environment(&repo);
    let open = repo
        .open()
        .with_ssh_key(Some(PathBuf::from("/keys/id_work")));
    open.push("origin", "main", false, None, no_progress)
        .unwrap();
    let environment = repo.read(".git/hook-environment");
    assert!(
        environment.contains("GIT_SSH_COMMAND=ssh -i '/keys/id_work' -o IdentitiesOnly=yes"),
        "{environment}"
    );
    repo.git(&["config", "core.sshCommand", "ssh -i mine"]);
    repo.commit_file("a.txt", "b\n", "second");
    open.push("origin", "main", false, None, no_progress)
        .unwrap();
    assert!(!repo.read(".git/hook-environment").contains("id_work"));
}

fn record_the_environment(repo: &TestRepo) {
    repo.write(
        "../hooks/pre-push",
        "#!/bin/sh\nenv > .git/hook-environment\n",
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let hook = repo.path.join("../hooks/pre-push");
        std::fs::set_permissions(hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn fails_authentication_without_a_credential() {
    let repo = TestRepo::new();
    let server = serve_unauthorized();
    let error = repo
        .open()
        .fetch(Some(&server.url), false, None, no_progress)
        .unwrap_err();
    assert!(matches!(error, Error::AuthenticationFailed), "{error:?}");
}
