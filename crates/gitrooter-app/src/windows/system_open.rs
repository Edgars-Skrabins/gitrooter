use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::windows::runnable::runs_when_opened;

const TERMINAL_VARIABLE: &str = "TERMINAL";
const LINUX_TERMINAL: &str = "x-terminal-emulator";
const WINDOWS_TERMINAL: &str = "wt.exe";
#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    MacOs,
    Linux,
}

impl Platform {
    pub fn current() -> Platform {
        if cfg!(windows) {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::MacOs
        } else {
            Platform::Linux
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    File,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub new_console: bool,
}

impl Launch {
    fn new(program: impl AsRef<OsStr>, args: &[&OsStr]) -> Launch {
        Launch {
            program: program.as_ref().to_os_string(),
            args: args.iter().map(|arg| arg.to_os_string()).collect(),
            new_console: false,
        }
    }
}

pub fn terminal_launch(
    platform: Platform,
    path: &Path,
    windows_terminal: bool,
    terminal: Option<OsString>,
) -> Launch {
    match platform {
        Platform::Windows if windows_terminal => {
            Launch::new("wt", &[OsStr::new("-d"), &escaped_for_wt(path)])
        }
        Platform::Windows => Launch {
            new_console: true,
            ..Launch::new("cmd", &[OsStr::new("/K")])
        },
        Platform::MacOs => Launch::new(
            "open",
            &[OsStr::new("-a"), OsStr::new("Terminal"), path.as_os_str()],
        ),
        Platform::Linux => Launch::new(
            terminal
                .filter(|program| !program.is_empty())
                .unwrap_or_else(|| OsString::from(LINUX_TERMINAL)),
            &[],
        ),
    }
}

fn escaped_for_wt(path: &Path) -> OsString {
    path.to_str().map_or_else(
        || path.as_os_str().to_os_string(),
        |path| path.replace(';', r"\;").into(),
    )
}

fn system_launch(platform: Platform, target: &OsStr) -> Launch {
    let program = match platform {
        Platform::Windows => "explorer",
        Platform::MacOs => "open",
        Platform::Linux => "xdg-open",
    };
    Launch::new(program, &[target])
}

pub fn open_terminal(path: &Path) -> std::io::Result<()> {
    let launch = terminal_launch(
        Platform::current(),
        path,
        windows_terminal_available(),
        std::env::var_os(TERMINAL_VARIABLE),
    );
    spawn(&launch, Some(path))
}

pub fn open_folder(path: &Path) -> std::io::Result<()> {
    spawn(&system_launch(Platform::current(), path.as_os_str()), None)
}

pub fn open_file(path: &Path) -> std::io::Result<Opened> {
    if runs_when_opened(path) {
        show_in_folder(path)?;
        return Ok(Opened::Folder);
    }
    spawn(&system_launch(Platform::current(), path.as_os_str()), None)?;
    Ok(Opened::File)
}

#[cfg(windows)]
fn show_in_folder(path: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let mut argument = OsString::from("/select,\"");
    argument.push(path);
    argument.push("\"");
    let mut child = Command::new("explorer").raw_arg(argument).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(not(windows))]
fn show_in_folder(path: &Path) -> std::io::Result<()> {
    open_folder(path.parent().unwrap_or(path))
}

pub fn open_address(address: &str) -> std::io::Result<()> {
    spawn(
        &system_launch(Platform::current(), OsStr::new(address)),
        None,
    )
}

fn spawn(launch: &Launch, dir: Option<&Path>) -> std::io::Result<()> {
    let mut command = Command::new(&launch.program);
    command
        .args(&launch.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    configure_console(&mut command, launch.new_console);
    let mut child = command.spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(windows)]
fn configure_console(command: &mut Command, new_console: bool) {
    use std::os::windows::process::CommandExt;
    if new_console {
        command.creation_flags(CREATE_NEW_CONSOLE);
    }
}

#[cfg(not(windows))]
fn configure_console(_command: &mut Command, _new_console: bool) {}

fn windows_terminal_available() -> bool {
    cfg!(windows)
        && std::env::var_os("PATH").is_some_and(|paths| {
            std::env::split_paths(&paths)
                .any(|dir| std::fs::symlink_metadata(dir.join(WINDOWS_TERMINAL)).is_ok())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(launch: &Launch) -> Vec<&str> {
        launch
            .args
            .iter()
            .map(|arg| arg.to_str().unwrap())
            .collect()
    }

    #[test]
    fn windows_prefers_windows_terminal() {
        let path = Path::new(r"D:\repo");
        let launch = terminal_launch(Platform::Windows, path, true, None);
        assert_eq!(launch.program, "wt");
        assert_eq!(arguments(&launch), ["-d", r"D:\repo"]);
        assert!(!launch.new_console);
        let launch = terminal_launch(Platform::Windows, Path::new(r"D:\a;b"), true, None);
        assert_eq!(arguments(&launch), ["-d", r"D:\a\;b"]);
        let launch = terminal_launch(Platform::Windows, path, false, None);
        assert_eq!(launch.program, "cmd");
        assert_eq!(arguments(&launch), ["/K"]);
        assert!(launch.new_console);
    }

    #[test]
    fn macos_opens_terminal_app() {
        let launch = terminal_launch(Platform::MacOs, Path::new("/repo"), false, None);
        assert_eq!(launch.program, "open");
        assert_eq!(arguments(&launch), ["-a", "Terminal", "/repo"]);
    }

    #[test]
    fn linux_uses_the_terminal_variable_or_the_default_emulator() {
        let path = Path::new("/repo");
        let launch = terminal_launch(Platform::Linux, path, false, Some("kitty".into()));
        assert_eq!(launch.program, "kitty");
        assert!(launch.args.is_empty());
        let launch = terminal_launch(Platform::Linux, path, false, Some("".into()));
        assert_eq!(launch.program, LINUX_TERMINAL);
        let launch = terminal_launch(Platform::Linux, path, false, None);
        assert_eq!(launch.program, LINUX_TERMINAL);
    }

    #[test]
    fn folders_and_addresses_open_with_the_system() {
        let path = OsStr::new("/repo");
        assert_eq!(system_launch(Platform::Windows, path).program, "explorer");
        assert_eq!(system_launch(Platform::MacOs, path).program, "open");
        let launch = system_launch(Platform::Linux, path);
        assert_eq!(launch.program, "xdg-open");
        assert_eq!(arguments(&launch), ["/repo"]);
    }
}
