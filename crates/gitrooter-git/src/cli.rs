use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::sync::OnceLock;

use crate::askpass::SSH_ASKPASS_REQUIRE;
use crate::text::{lossy, without_credentials};
use crate::{Error, Result};

const MINIMUM_VERSION: GitVersion = GitVersion {
    major: 2,
    minor: 40,
    patch: 0,
};

#[cfg(windows)]
const EXECUTABLE_NAME: &str = "git.exe";
#[cfg(not(windows))]
const EXECUTABLE_NAME: &str = "git";

static LOCATED: OnceLock<GitCli> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GitVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl GitVersion {
    pub fn parse(text: &str) -> Option<GitVersion> {
        let version = text.trim().strip_prefix("git version ")?;
        let mut numbers = version
            .split(|c: char| !c.is_ascii_digit())
            .take(3)
            .map(|part| part.parse::<u32>().ok());
        let major = numbers.next()??;
        let minor = numbers.next()??;
        let patch = numbers.next().flatten().unwrap_or(0);
        Some(GitVersion {
            major,
            minor,
            patch,
        })
    }
}

impl fmt::Display for GitVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCli {
    executable: PathBuf,
    version: GitVersion,
    environment: Vec<(OsString, OsString)>,
    askpass: Option<PathBuf>,
    ssh_key: Option<PathBuf>,
}

impl GitCli {
    pub fn locate() -> Result<GitCli> {
        if let Some(cli) = LOCATED.get() {
            return Ok(cli.clone());
        }
        let mut last_error = Error::GitNotFound;
        for candidate in candidate_executables() {
            match GitCli::from_executable(&candidate) {
                Ok(cli) => return Ok(LOCATED.get_or_init(|| cli).clone()),
                Err(error @ Error::UnsupportedGitVersion { .. }) => last_error = error,
                Err(_) => {}
            }
        }
        Err(last_error)
    }

    pub fn from_executable(executable: &Path) -> Result<GitCli> {
        if !executable.is_file() {
            return Err(Error::GitNotFound);
        }
        let mut command = Command::new(executable);
        configure(&mut command);
        command.arg("--version");
        let output = command.output().map_err(|_| Error::GitNotFound)?;
        if !output.status.success() {
            return Err(Error::GitNotFound);
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let version = GitVersion::parse(&text).ok_or_else(|| Error::UnexpectedOutput {
            message: text.trim().to_owned(),
        })?;
        if version < MINIMUM_VERSION {
            return Err(Error::UnsupportedGitVersion {
                version: version.to_string(),
            });
        }
        Ok(GitCli {
            executable: executable.to_path_buf(),
            version,
            environment: Vec::new(),
            askpass: None,
            ssh_key: None,
        })
    }

    pub fn with_env<K, V>(mut self, key: K, value: V) -> GitCli
    where
        K: Into<OsString>,
        V: Into<OsString>,
    {
        self.environment.push((key.into(), value.into()));
        self
    }

    pub fn with_askpass(mut self, program: impl Into<PathBuf>) -> GitCli {
        self.askpass = Some(program.into());
        self
    }

    pub fn askpass(&self) -> Option<&Path> {
        self.askpass.as_deref()
    }

    pub fn with_ssh_key(mut self, key: Option<PathBuf>) -> GitCli {
        self.ssh_key = key;
        self
    }

    pub(crate) fn ssh_key(&self) -> Option<&Path> {
        self.ssh_key.as_deref()
    }

    pub(crate) fn has_env(&self, name: &str) -> bool {
        std::env::var_os(name).is_some() || self.environment.iter().any(|(key, _)| key == name)
    }

    pub(crate) fn ssh_askpass(&self) -> Option<&Path> {
        self.askpass()
            .filter(|_| !self.has_env("SSH_ASKPASS") && !self.has_env(SSH_ASKPASS_REQUIRE))
    }

    pub fn executable(&self) -> &Path {
        &self.executable
    }

    pub fn version(&self) -> GitVersion {
        self.version
    }

    pub fn command(&self, dir: &Path) -> Command {
        let mut command = Command::new(&self.executable);
        command.current_dir(dir);
        configure(&mut command);
        command.envs(self.environment.iter().map(|(key, value)| (key, value)));
        command.args([
            "--literal-pathspecs",
            "-c",
            "color.ui=false",
            "-c",
            "core.quotepath=false",
        ]);
        command
    }

    pub fn config_value(&self, dir: &Path, key: &str) -> Result<Option<String>> {
        let output = self.output(dir, ["config", "--get", key])?;
        let value = lossy(&output.stdout).trim().to_owned();
        Ok((output.status.success() && !value.is_empty()).then_some(value))
    }

    pub fn output<I, S>(&self, dir: &Path, args: I) -> Result<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut command = self.command(dir);
        command.args(args);
        Ok(command.output()?)
    }

    pub fn run<I, S>(&self, dir: &Path, args: I) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<S> = args.into_iter().collect();
        let output = self.output(dir, &args)?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(failed(&args, output.status, &output.stderr))
        }
    }

    pub(crate) fn run_by_line<S: AsRef<OsStr>>(
        &self,
        dir: &Path,
        args: &[S],
        mut each: impl FnMut(&[u8]),
    ) -> Result<()> {
        let mut command = self.command(dir);
        command
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let (read, errors) = std::thread::scope(|scope| {
            let errors = scope.spawn(move || {
                let mut errors = Vec::new();
                if let Some(mut stderr) = stderr {
                    stderr.read_to_end(&mut errors).ok();
                }
                errors
            });
            let read = stdout.map_or(Ok(()), |stdout| {
                each_line(BufReader::new(stdout), &mut each)
            });
            (read, errors.join().unwrap_or_default())
        });
        let status = child.wait()?;
        if !status.success() {
            return Err(failed(args, status, &errors));
        }
        Ok(read?)
    }
}

fn each_line(mut source: impl BufRead, each: &mut impl FnMut(&[u8])) -> std::io::Result<()> {
    let mut line = Vec::new();
    while source.read_until(b'\n', &mut line)? > 0 {
        each(line.strip_suffix(b"\n").unwrap_or(&line));
        line.clear();
    }
    Ok(())
}

fn failed<S: AsRef<OsStr>>(args: &[S], status: ExitStatus, stderr: &[u8]) -> Error {
    Error::GitFailed {
        args: args
            .iter()
            .map(|arg| without_credentials(&arg.as_ref().to_string_lossy()))
            .collect(),
        code: status.code(),
        stderr: without_credentials(String::from_utf8_lossy(stderr).trim()),
    }
}

fn configure(command: &mut Command) {
    command
        .arg("--no-pager")
        .env("LC_ALL", "C")
        .env("LANGUAGE", "C")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_PAGER", "cat")
        .env("PAGER", "cat")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null());
    hide_console_window(command);
}

#[cfg(windows)]
pub(crate) fn hide_console_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub(crate) fn hide_console_window(_command: &mut Command) {}

fn candidate_executables() -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join(EXECUTABLE_NAME))
                .collect()
        })
        .unwrap_or_default();
    candidates.extend(common_locations());
    candidates
}

#[cfg(windows)]
fn common_locations() -> Vec<PathBuf> {
    let mut locations = Vec::new();
    for variable in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Some(dir) = std::env::var_os(variable) {
            locations.push(
                PathBuf::from(dir)
                    .join("Git")
                    .join("cmd")
                    .join(EXECUTABLE_NAME),
            );
        }
    }
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        locations.push(
            PathBuf::from(dir)
                .join("Programs")
                .join("Git")
                .join("cmd")
                .join(EXECUTABLE_NAME),
        );
    }
    if let Some(dir) = std::env::var_os("USERPROFILE") {
        locations.push(
            PathBuf::from(dir)
                .join("scoop")
                .join("shims")
                .join(EXECUTABLE_NAME),
        );
    }
    locations
}

#[cfg(not(windows))]
fn common_locations() -> Vec<PathBuf> {
    [
        "/usr/bin/git",
        "/usr/local/bin/git",
        "/opt/homebrew/bin/git",
        "/opt/local/bin/git",
    ]
    .iter()
    .map(PathBuf::from)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_release_versions() {
        assert_eq!(
            GitVersion::parse("git version 2.43.0\n"),
            Some(GitVersion {
                major: 2,
                minor: 43,
                patch: 0
            })
        );
    }

    #[test]
    fn parses_platform_suffixed_versions() {
        assert_eq!(
            GitVersion::parse("git version 2.56.1.windows.1"),
            Some(GitVersion {
                major: 2,
                minor: 56,
                patch: 1
            })
        );
        assert_eq!(
            GitVersion::parse("git version 2.39.3 (Apple Git-146)"),
            Some(GitVersion {
                major: 2,
                minor: 39,
                patch: 3
            })
        );
    }

    #[test]
    fn lines_are_read_without_their_ending() {
        let mut lines = Vec::new();
        each_line(&b"one\r\n\ntwo"[..], &mut |line| {
            lines.push(line.to_vec());
        })
        .unwrap();
        assert_eq!(lines, [&b"one\r"[..], b"", b"two"]);
    }

    #[test]
    fn rejects_unknown_output() {
        assert_eq!(GitVersion::parse("hello"), None);
    }

    #[test]
    fn orders_versions() {
        assert!(GitVersion::parse("git version 2.39.9").unwrap() < MINIMUM_VERSION);
        assert!(GitVersion::parse("git version 2.40.0").unwrap() >= MINIMUM_VERSION);
    }
}
