use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use gitrooter_store::StorePaths;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;
use uuid::Uuid;

const ACCEPTED: &str = "accepted";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
const OPEN_TIMEOUT: Duration = Duration::from_secs(5);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(6);
const RETRY_DELAY: Duration = Duration::from_millis(100);
const MAX_REQUEST_LENGTH: u64 = 256 * 1024;

pub enum Start {
    First(Instance),
    HandedOver,
    Unanswered,
}

pub struct Instance {
    lock: File,
    listener: TcpListener,
    token: String,
}

pub struct OpenRequest {
    pub repository: Option<PathBuf>,
    accepted: mpsc::Sender<()>,
}

#[derive(Serialize, Deserialize)]
struct Address {
    port: u16,
    token: String,
    process: u32,
}

#[derive(Serialize, Deserialize)]
struct Message {
    token: String,
    repository: Option<PathBuf>,
}

pub fn start(
    paths: &StorePaths,
    repository: Option<PathBuf>,
    patience: Duration,
) -> io::Result<Start> {
    let started = Instant::now();
    loop {
        if let Some(instance) = Instance::claim(paths)? {
            return Ok(Start::First(instance));
        }
        match hand_over(paths, repository.clone()) {
            Ok(()) => return Ok(Start::HandedOver),
            Err(_) if started.elapsed() < patience => thread::sleep(RETRY_DELAY),
            Err(_) => return Ok(Start::Unanswered),
        }
    }
}

impl Instance {
    fn claim(paths: &StorePaths) -> io::Result<Option<Instance>> {
        fs::create_dir_all(paths.data_dir())?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(paths.instance_lock_file())?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let token = Uuid::new_v4().to_string();
        let address = Address {
            port: listener.local_addr()?.port(),
            token: token.clone(),
            process: std::process::id(),
        };
        write_private(
            paths.instance_address_file(),
            &serde_json::to_vec(&address)?,
        )?;
        Ok(Some(Instance {
            lock,
            listener,
            token,
        }))
    }

    pub fn serve(self, requests: UnboundedSender<OpenRequest>) -> File {
        let (listener, token) = (self.listener, self.token);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let answered = stream.and_then(|stream| answer(stream, &token, &requests));
                if let Err(error) = answered {
                    tracing::warn!(%error, "could not answer another start of GitRooter");
                }
            }
        });
        self.lock
    }
}

impl OpenRequest {
    pub fn accept(&self) {
        let _ = self.accepted.send(());
    }
}

fn answer(
    mut stream: TcpStream,
    token: &str,
    requests: &UnboundedSender<OpenRequest>,
) -> io::Result<()> {
    stream.set_read_timeout(Some(REQUEST_TIMEOUT))?;
    stream.set_write_timeout(Some(REQUEST_TIMEOUT))?;
    let mut line = String::new();
    BufReader::new((&stream).take(MAX_REQUEST_LENGTH)).read_line(&mut line)?;
    let message: Message = serde_json::from_str(&line)?;
    if message.token != token {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let (accepted, answers) = mpsc::channel();
    let request = OpenRequest {
        repository: message.repository,
        accepted,
    };
    requests.send(request).map_err(io::Error::other)?;
    answers
        .recv_timeout(OPEN_TIMEOUT)
        .map_err(io::Error::other)?;
    writeln!(stream, "{ACCEPTED}")
}

fn hand_over(paths: &StorePaths, repository: Option<PathBuf>) -> io::Result<()> {
    let address: Address = serde_json::from_slice(&fs::read(paths.instance_address_file())?)?;
    let target = SocketAddr::from((Ipv4Addr::LOCALHOST, address.port));
    let mut stream = TcpStream::connect_timeout(&target, CONNECT_TIMEOUT)?;
    stream.set_read_timeout(Some(ANSWER_TIMEOUT))?;
    stream.set_write_timeout(Some(REQUEST_TIMEOUT))?;
    allow_focus(address.process);
    let message = Message {
        token: address.token,
        repository,
    };
    writeln!(stream, "{}", serde_json::to_string(&message)?)?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    if line.trim_end() == ACCEPTED {
        Ok(())
    } else {
        Err(io::ErrorKind::ConnectionRefused.into())
    }
}

fn write_private(path: PathBuf, contents: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(contents)
}

#[cfg(windows)]
fn allow_focus(process: u32) {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(process);
    }
}

#[cfg(not(windows))]
fn allow_focus(_process: u32) {}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;

    const PATIENCE: Duration = Duration::from_millis(300);

    fn paths(dir: &TempDir) -> StorePaths {
        StorePaths::new(dir.path(), dir.path())
    }

    fn first(paths: &StorePaths) -> Instance {
        match start(paths, None, PATIENCE).unwrap() {
            Start::First(instance) => instance,
            _ => panic!("another instance is running"),
        }
    }

    #[test]
    fn a_later_start_hands_its_folder_to_the_first() {
        let dir = TempDir::new().unwrap();
        let paths = paths(&dir);
        let (sender, mut receiver) = unbounded_channel();
        let lock = first(&paths).serve(sender);
        let opened = thread::spawn(move || {
            let request: OpenRequest = receiver.blocking_recv().unwrap();
            request.accept();
            request.repository
        });
        let folder = Some(PathBuf::from("some folder"));
        let later = start(&paths, folder.clone(), PATIENCE).unwrap();
        assert!(matches!(later, Start::HandedOver));
        assert_eq!(opened.join().unwrap(), folder);
        drop(lock);
        first(&paths);
    }

    #[test]
    fn a_silent_first_start_is_reported() {
        let dir = TempDir::new().unwrap();
        let paths = paths(&dir);
        let (sender, receiver) = unbounded_channel();
        let _lock = first(&paths).serve(sender);
        drop(receiver);
        let later = start(&paths, None, PATIENCE).unwrap();
        assert!(matches!(later, Start::Unanswered));
    }

    #[test]
    fn requests_need_the_token() {
        let dir = TempDir::new().unwrap();
        let paths = paths(&dir);
        let (sender, mut receiver) = unbounded_channel();
        let _lock = first(&paths).serve(sender);
        let mut address: Address =
            serde_json::from_slice(&fs::read(paths.instance_address_file()).unwrap()).unwrap();
        address.token = "guessed".to_owned();
        fs::write(
            paths.instance_address_file(),
            serde_json::to_vec(&address).unwrap(),
        )
        .unwrap();
        assert!(hand_over(&paths, None).is_err());
        assert!(receiver.try_recv().is_err());
    }
}
