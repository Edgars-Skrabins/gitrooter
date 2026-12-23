use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::askpass::configure_ssh;
use crate::progress::run_streaming;
use crate::text::lossy;
use crate::write::Failure;
use crate::{CancelFlag, GitCli, Result};

const PUBLIC_KEY_EXTENSION: &str = "pub";
const CHECK_ALIAS: &str = "gitrooter-check-key";
const GREETING_START: &str = "Hi ";
const GREETING_END: &str = "! You've successfully authenticated";
const COMMAND_START: &str = "ssh -i '";
const COMMAND_END: &str = "' -o IdentitiesOnly=yes";
const QUOTE_IN_KEY: &str = r"'\''";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshKey {
    pub path: PathBuf,
    pub kind: String,
    pub comment: String,
}

pub fn ssh_keys(folder: &Path) -> Vec<SshKey> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut keys: Vec<SshKey> = entries
        .flatten()
        .filter_map(|entry| ssh_key(&entry.path()))
        .collect();
    keys.sort_by(|left, right| left.path.cmp(&right.path));
    keys
}

pub fn ssh_command(key: &Path) -> String {
    let key = key
        .to_string_lossy()
        .replace('\\', "/")
        .replace('%', "%%")
        .replace('\'', r"'\''");
    format!("{COMMAND_START}{key}{COMMAND_END}")
}

pub fn uses_only_a_key(command: &str) -> bool {
    command
        .strip_prefix(COMMAND_START)
        .and_then(|rest| rest.strip_suffix(COMMAND_END))
        .is_some_and(|key| !key.replace(QUOTE_IN_KEY, "").contains('\''))
}

pub fn check_ssh_key(cli: &GitCli, key: &Path, host: &str, cancel: &CancelFlag) -> Result<String> {
    let dir = key.parent().unwrap_or(key);
    let args = [
        OsString::from("-c"),
        OsString::from(format!(
            "alias.{CHECK_ALIAS}=!{} -T git@{host}",
            ssh_command(key)
        )),
        OsString::from(CHECK_ALIAS),
    ];
    let mut command = cli.command(dir);
    configure_ssh(&mut command, cli, dir)?;
    command.args(&args);
    let output = run_streaming(command, Some(cancel), &mut |_| {})?;
    let answer = format!("{}\n{}", lossy(&output.stdout), lossy(&output.stderr));
    greeted_login(&answer)
        .ok_or_else(|| Failure::new(dir.to_path_buf(), &args, &output).into_error(|_| Vec::new()))
}

fn ssh_key(public: &Path) -> Option<SshKey> {
    if public.extension()? != PUBLIC_KEY_EXTENSION {
        return None;
    }
    let path = public.with_extension("");
    if !path.is_file() {
        return None;
    }
    let content = fs::read_to_string(public).ok()?;
    let mut parts = content.trim().splitn(3, ' ');
    let kind = parts.next()?;
    parts.next()?;
    Some(SshKey {
        path,
        kind: kind.trim_start_matches("ssh-").to_owned(),
        comment: parts.next().unwrap_or_default().to_owned(),
    })
}

fn greeted_login(answer: &str) -> Option<String> {
    answer.lines().find_map(|line| {
        let (login, _) = line
            .trim()
            .strip_prefix(GREETING_START)?
            .split_once(GREETING_END)?;
        Some(login.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn keys_with_both_halves_are_listed() {
        let dir = TempDir::new().unwrap();
        let write = |name: &str, content: &str| fs::write(dir.path().join(name), content).unwrap();
        write("id_work", "private");
        write("id_work.pub", "ssh-ed25519 AAAA dana at work\n");
        write("id_home", "private");
        write("id_home.pub", "ssh-rsa BBBB");
        write("lonely.pub", "ssh-ed25519 CCCC");
        write("known_hosts", "github.com ssh-ed25519 DDDD");
        let keys = ssh_keys(dir.path());
        let found: Vec<(&Path, &str, &str)> = keys
            .iter()
            .map(|key| (key.path.as_path(), key.kind.as_str(), key.comment.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                (dir.path().join("id_home").as_path(), "rsa", ""),
                (
                    dir.path().join("id_work").as_path(),
                    "ed25519",
                    "dana at work"
                ),
            ]
        );
        assert!(ssh_keys(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn key_paths_reach_ssh_unchanged() {
        assert_eq!(
            ssh_command(Path::new("C:\\Users\\dana o'neil\\100%\\id")),
            r"ssh -i 'C:/Users/dana o'\''neil/100%%/id' -o IdentitiesOnly=yes"
        );
        for key in ["C:\\Users\\dana o'neil\\100%\\id", "/home/dana/.ssh/id"] {
            assert!(uses_only_a_key(&ssh_command(Path::new(key))), "{key}");
        }
        for other in [
            "ssh -i key",
            "ssh -i 'a'; calc '' -o IdentitiesOnly=yes",
            "ssh -i 'a' -o ProxyCommand=calc -o 'b' -o IdentitiesOnly=yes",
            "ssh -i 'a' -o IdentitiesOnly=yes; calc",
        ] {
            assert!(!uses_only_a_key(other), "{other}");
        }
    }

    #[test]
    fn the_greeting_names_the_account() {
        let answer = "warning: something\nHi octocat! You've successfully authenticated, but GitHub does not provide shell access.";
        assert_eq!(greeted_login(answer).as_deref(), Some("octocat"));
        assert_eq!(
            greeted_login("git@github.com: Permission denied (publickey)."),
            None
        );
    }
}
