use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gitrooter_git::{Error, HttpsCredential, Repository};

use crate::support::{TestRepo, no_progress};

const EXPECTED_AUTHORIZATION: &str = "Basic b2N0b2NhdDpzZWNyZXQtdG9rZW4=";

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

fn credential() -> HttpsCredential {
    HttpsCredential {
        username: "octocat".to_owned(),
        token: "secret-token".to_owned(),
    }
}

fn serve_unauthorized() -> (String, JoinHandle<Vec<Option<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!(
        "http://127.0.0.1:{}/repo.git",
        listener.local_addr().unwrap().port()
    );
    let handle = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut seen = Vec::new();
        while Instant::now() < deadline && seen.len() < 2 {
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
            let mut stream = stream;
            stream
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"test\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
            let finished = authorization.is_some();
            seen.push(authorization);
            if finished {
                break;
            }
        }
        seen
    });
    (url, handle)
}

#[test]
fn answers_prompts_from_the_environment() {
    let output = Command::new(helper())
        .arg("Password for 'https://octocat@github.com': ")
        .env("GITROOTER_ASKPASS", "1")
        .env("GITROOTER_ASKPASS_USERNAME", "octocat")
        .env("GITROOTER_ASKPASS_TOKEN", "secret-token")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "secret-token"
    );
    let output = Command::new(helper())
        .args(["--askpass", "Username for 'https://github.com': "])
        .env("GITROOTER_ASKPASS_USERNAME", "octocat")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "octocat");
    let output = Command::new(helper())
        .arg("Something else? ")
        .output()
        .unwrap();
    assert!(!output.status.success());
}

#[test]
fn sends_the_credential_through_the_askpass_helper() {
    let repo = TestRepo::new();
    let cli = repo.cli().with_askpass(helper());
    let open = Repository::open_with_cli(&repo.path, cli).unwrap();
    let (url, server) = serve_unauthorized();
    let error = open
        .fetch(Some(&url), false, Some(&credential()), no_progress)
        .unwrap_err();
    assert!(matches!(error, Error::AuthenticationFailed), "{error:?}");
    let seen = server.join().unwrap();
    assert_eq!(
        seen.last().cloned().flatten().as_deref(),
        Some(EXPECTED_AUTHORIZATION)
    );
    let text = std::fs::read_dir(repo.path.join(".git"))
        .unwrap()
        .filter_map(|entry| std::fs::read(entry.unwrap().path()).ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .collect::<String>();
    assert!(!text.contains("secret-token"));
}

#[test]
fn fails_authentication_without_a_credential() {
    let repo = TestRepo::new();
    let (url, server) = serve_unauthorized();
    let error = repo
        .open()
        .fetch(Some(&url), false, None, no_progress)
        .unwrap_err();
    assert!(matches!(error, Error::AuthenticationFailed), "{error:?}");
    drop(server);
}
