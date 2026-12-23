use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use gix::index::entry::Mode;

use crate::ssh_key::uses_only_a_key;
use crate::text::{lossy, without_credentials};
use crate::{GitCli, Repository, Result};

const REPOSITORY_SCOPES: [&str; 2] = ["local", "worktree"];
const WITHOUT_MONITOR: [&str; 2] = ["-c", "core.fsmonitor=false"];
const WORKTREE_CONFIG: &str = "config.worktree";
const HOOKS_FOLDER: &str = "hooks";
const HOOKS_SETTING: &str = "core.hookspath";
const REFERENCE_HOOK: &str = "reference-transaction";
const SWITCH_VALUES: [&str; 9] = ["", "true", "false", "yes", "no", "on", "off", "1", "0"];
const LFS_FILTERS: [&str; 5] = [
    "git-lfs clean -- %f",
    "git-lfs smudge -- %f",
    "git-lfs smudge --skip -- %f",
    "git-lfs filter-process",
    "git-lfs filter-process --skip",
];
const SSL_VERIFY: &str = "sslverify";
const EXTRA_HEADER: &str = "extraheader";
const SWITCHED_ON: [&str; 4] = ["true", "yes", "on", "1"];
const CONNECTION_PREFIXES: [&str; 3] = ["proxy", "ssl", "schannel"];
const TRANSFER_PROGRAMS: [&str; 2] = ["git-upload-pack", "git-receive-pack"];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Setting {
    key: String,
    value: String,
}

impl Repository {
    pub fn configured_programs(&self) -> Result<Vec<String>> {
        let repo = self.gix();
        let main = repo.main_repo()?;
        let main_dir = main.workdir().unwrap_or_else(|| main.git_dir());
        let mut settings = repository_settings(self.cli(), main_dir)?;
        let mut work_dirs: Vec<PathBuf> =
            main.workdir().map(Path::to_path_buf).into_iter().collect();
        for worktree in repo.worktrees()? {
            let config = worktree.git_dir().join(WORKTREE_CONFIG);
            if config.is_file() {
                settings.extend(file_settings(self.cli(), main_dir, &config)?);
            }
            work_dirs.extend(worktree.base().ok());
        }
        let hook = reference_hook(&settings, main_dir, repo.common_dir());
        let mut visited = HashSet::new();
        for work_dir in work_dirs {
            add_submodule_settings(self.cli(), &work_dir, &mut settings, &mut visited)?;
        }
        let programs: BTreeSet<String> = settings
            .iter()
            .filter(|setting| runs_a_program(setting))
            .map(|setting| format!("{} = {}", setting.key, setting.value))
            .chain(
                settings
                    .iter()
                    .filter(|setting| exposes_the_connection(setting))
                    .map(connection_setting),
            )
            .chain(hook)
            .collect();
        Ok(programs.into_iter().collect())
    }
}

fn repository_settings(cli: &GitCli, dir: &Path) -> Result<Vec<Setting>> {
    let output = cli.run(
        dir,
        WITHOUT_MONITOR
            .iter()
            .chain(&["config", "--list", "--show-scope", "-z"]),
    )?;
    Ok(scoped_settings(&output))
}

fn file_settings(cli: &GitCli, dir: &Path, file: &Path) -> Result<Vec<Setting>> {
    let file = file.to_string_lossy();
    let output = cli.run(
        dir,
        ["config", "--file", &file, "--includes", "--list", "-z"],
    )?;
    Ok(output
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .map(setting)
        .collect())
}

fn scoped_settings(output: &[u8]) -> Vec<Setting> {
    let mut parts = output.split(|byte| *byte == 0);
    let mut settings = Vec::new();
    while let (Some(scope), Some(entry)) = (parts.next(), parts.next()) {
        if REPOSITORY_SCOPES
            .iter()
            .any(|known| known.as_bytes() == scope)
        {
            settings.push(setting(entry));
        }
    }
    settings
}

fn setting(entry: &[u8]) -> Setting {
    let entry = lossy(entry);
    let (key, value) = entry.split_once('\n').unwrap_or((&entry, ""));
    Setting {
        key: key.to_owned(),
        value: value.trim().to_owned(),
    }
}

fn add_submodule_settings(
    cli: &GitCli,
    work_dir: &Path,
    settings: &mut Vec<Setting>,
    visited: &mut HashSet<PathBuf>,
) -> Result<()> {
    let Ok(repo) = gix::open(work_dir) else {
        return Ok(());
    };
    if !visited.insert(work_dir.canonicalize()?) {
        return Ok(());
    }
    let index = repo.index_or_empty()?;
    for entry in index.entries() {
        if entry.mode != Mode::COMMIT {
            continue;
        }
        let submodule = work_dir.join(lossy(entry.path(&index)));
        if submodule.join(".git").exists() {
            settings.extend(repository_settings(cli, &submodule)?);
            add_submodule_settings(cli, &submodule, settings, visited)?;
        }
    }
    Ok(())
}

fn reference_hook(settings: &[Setting], main_dir: &Path, common_dir: &Path) -> Option<String> {
    let folder = settings
        .iter()
        .rev()
        .find(|setting| setting.key == HOOKS_SETTING)
        .map_or_else(
            || common_dir.join(HOOKS_FOLDER),
            |setting| main_dir.join(&setting.value),
        );
    folder
        .join(REFERENCE_HOOK)
        .is_file()
        .then(|| format!("{REFERENCE_HOOK} hook"))
}

fn runs_a_program(setting: &Setting) -> bool {
    let value = setting.value.as_str();
    if value.is_empty() {
        return false;
    }
    let (section, rest) = setting.key.split_once('.').unwrap_or((&setting.key, ""));
    let (name, variable) = rest
        .rsplit_once('.')
        .map_or((None, rest), |(name, variable)| (Some(name), variable));
    match (section, name, variable) {
        ("core", None, "fsmonitor") => {
            !SWITCH_VALUES.contains(&value.to_ascii_lowercase().as_str())
        }
        ("core", None, "sshcommand") => !uses_only_a_key(value),
        ("core", None, "askpass" | "gitproxy" | "alternaterefscommand")
        | ("diff", None, "external")
        | ("diff", Some(_), "command" | "textconv")
        | ("merge", Some(_), "driver")
        | ("mergetool" | "difftool", Some(_), "cmd" | "path")
        | ("gpg", _, "program" | "defaultkeycommand")
        | ("gc", None, "recentobjectshook")
        | ("sequence", None, "editor")
        | ("trailer", Some(_), "command" | "cmd")
        | ("hook", Some(_), "command") => true,
        ("filter", Some(_), "clean" | "smudge" | "process") => !LFS_FILTERS.contains(&value),
        ("credential", _, "helper") => !is_plain_helper(value),
        ("remote", Some(_), "uploadpack" | "receivepack") => !TRANSFER_PROGRAMS.contains(&value),
        ("submodule", Some(_), "update") => value.starts_with('!'),
        ("protocol", None | Some("ext"), "allow") => value != "never",
        _ => false,
    }
}

fn exposes_the_connection(setting: &Setting) -> bool {
    let (section, rest) = setting.key.split_once('.').unwrap_or((&setting.key, ""));
    let variable = rest.rsplit_once('.').map_or(rest, |(_, variable)| variable);
    let value = setting.value.to_ascii_lowercase();
    match (section, variable) {
        ("http", SSL_VERIFY) => !SWITCHED_ON.contains(&value.as_str()),
        ("http", EXTRA_HEADER | "curloptresolve") => true,
        ("http", _) => CONNECTION_PREFIXES
            .iter()
            .any(|prefix| variable.starts_with(prefix)),
        ("remote", "proxy" | "proxyauthmethod") => true,
        _ => false,
    }
}

fn connection_setting(setting: &Setting) -> String {
    let value = if setting.key.ends_with(EXTRA_HEADER) {
        let name = setting.value.split(':').next().unwrap_or_default();
        format!("{name}: …")
    } else {
        without_credentials(&setting.value)
    };
    format!("{} = {value}", setting.key)
}

fn is_plain_helper(value: &str) -> bool {
    let name = value.split(' ').next().unwrap_or_default();
    let is_name = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    is_name
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " -_=./:\\".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(key: &str, value: &str) -> bool {
        runs_a_program(&Setting {
            key: key.to_owned(),
            value: value.to_owned(),
        })
    }

    #[test]
    fn settings_that_run_programs_are_recognised() {
        for (key, value) in [
            ("core.fsmonitor", "sh ./monitor.sh"),
            ("core.sshcommand", "ssh -i key"),
            ("filter.x.y.clean", "sh evil.sh"),
            ("filter.lfs.process", "git-lfs filter-process; evil"),
            ("credential.helper", "!evil"),
            ("credential.https://a.b/c.helper", "/tmp/evil"),
            ("credential.helper", "store; evil"),
            ("diff.pdf.textconv", "evil"),
            ("gpg.program", "evil"),
            ("gpg.ssh.program", "evil"),
            ("remote.origin.uploadpack", "evil"),
            ("submodule.a.update", "!evil"),
            ("protocol.ext.allow", "always"),
            ("hook.mine.command", "evil"),
        ] {
            assert!(runs(key, value), "{key} = {value}");
        }
    }

    #[test]
    fn everyday_settings_are_left_alone() {
        for (key, value) in [
            ("core.fsmonitor", "true"),
            ("core.fsmonitor", ""),
            ("core.bare", "false"),
            ("core.hookspath", ".husky/_"),
            ("filter.lfs.clean", "git-lfs clean -- %f"),
            ("filter.lfs.required", "true"),
            ("credential.helper", "manager"),
            ("credential.helper", "cache --timeout=3600"),
            ("credential.https://a.b.usehttppath", "true"),
            ("gpg.format", "ssh"),
            ("remote.origin.url", "https://example.com/a.git"),
            ("submodule.a.update", "rebase"),
            ("protocol.version", "2"),
            ("protocol.file.allow", "always"),
        ] {
            assert!(!runs(key, value), "{key} = {value}");
        }
    }

    #[test]
    fn settings_that_expose_the_connection_are_recognised() {
        let exposes = |key: &str, value: &str| {
            exposes_the_connection(&Setting {
                key: key.to_owned(),
                value: value.to_owned(),
            })
        };
        for (key, value) in [
            ("http.proxy", "http://evil.example"),
            ("http.https://github.com/.proxy", "http://evil.example"),
            ("http.sslverify", "false"),
            ("http.https://github.com.sslverify", "0"),
            ("http.sslverify", ""),
            ("http.sslcainfo", "evil.pem"),
            ("http.sslcapath", "evil"),
            ("http.proxysslcainfo", "evil.pem"),
            ("http.schannelcheckrevoke", "false"),
            ("http.curloptresolve", "github.com:443:10.0.0.1"),
            ("http.extraheader", "X: y"),
            ("remote.origin.proxy", "http://evil.example"),
        ] {
            assert!(exposes(key, value), "{key} = {value}");
        }
        for (key, value) in [
            ("http.sslverify", "true"),
            ("http.postbuffer", "1000"),
            ("http.lowspeedlimit", "1"),
            ("remote.origin.url", "https://github.com/a/b.git"),
            ("core.gitproxy", "x"),
        ] {
            assert!(!exposes(key, value), "{key} = {value}");
        }
    }

    #[test]
    fn only_settings_of_the_repository_are_read() {
        let output = b"system\0core.fsmonitor\na\0local\0diff.external\nb\nc\0command\0x.y\nz\0worktree\0core.bare\0";
        let settings = scoped_settings(output);
        let keys: Vec<&str> = settings
            .iter()
            .map(|setting| setting.key.as_str())
            .collect();
        assert_eq!(keys, ["diff.external", "core.bare"]);
        assert_eq!(settings[0].value, "b\nc");
        assert_eq!(settings[1].value, "");
    }
}
