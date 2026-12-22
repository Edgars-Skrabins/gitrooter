use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::cancel::{isolate, kill_when_cancelled};
use crate::ref_names::STASH_REF;
use crate::text::{lossy, without_credentials};
use crate::{CancelFlag, CommitId, Error, HeadState, Operation, Repository, Result};

const NOT_A_REPOSITORY: &[&str] = &["not a git repository"];
const AUTHENTICATION_FAILED: &[&str] = &[
    "Authentication failed",
    "could not read Username",
    "could not read Password",
    "terminal prompts disabled",
    "Invalid username or password",
    "HTTP Basic: Access denied",
    "returned error: 401",
    "returned error: 403",
];
const SSH_KEY_REJECTED: &[&str] = &["Permission denied (publickey"];
const HOST_KEY_CHANGED: &[&str] = &["REMOTE HOST IDENTIFICATION HAS CHANGED"];
const HOST_KEY_UNKNOWN: &[&str] = &["Host key verification failed"];
const IDENTITY_UNKNOWN: &[&str] = &["Please tell me who you are"];
const UNCOMMITTED_CHANGES: &[&str] = &[
    "would be overwritten by",
    "Please commit your changes or stash them",
    "Please commit or stash them",
    "You have unstaged changes",
    "Your index contains uncommitted changes",
    "contains uncommitted changes",
];
const NOTHING_TO_COMMIT: &[&str] = &[
    "nothing to commit",
    "nothing added to commit",
    "no changes added to commit",
    "No local changes to save",
];
const REJECTED_MARKERS: &[&str] = &["[rejected]", "[remote rejected]"];
const STALE_LEASE: &str = "stale info";
const PUSH_FAILED: &str = "failed to push some refs";
const INDEX_LOCK: &str = "index.lock";
const INDEX_LOCKED: &str = "index.lock': File exists";
const CONFLICT_MARKER: &str = "CONFLICT";
const STASH: &str = "stash";
const INDEX_COMMANDS: &[&str] = &[
    "add", "apply", "checkout", "commit", "reset", "rm", "switch",
];
const INTEGRATION_COMMANDS: &[&str] =
    &["cherry-pick", "merge", "rebase", "revert", STASH, "switch"];
const PATHS_FROM_INPUT: &[&str] = &["--pathspec-from-file=-", "--pathspec-file-nul"];
const PATH_GROUP_BYTES: usize = 16_000;
const INDEX_LOCK_RETRIES: usize = 10;
const INDEX_LOCK_DELAY: Duration = Duration::from_millis(60);

pub(crate) struct Failure {
    pub(crate) dir: PathBuf,
    pub(crate) args: Vec<String>,
    pub(crate) code: Option<i32>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

impl Failure {
    pub(crate) fn new(dir: PathBuf, args: &[OsString], output: &Output) -> Failure {
        Failure {
            dir,
            args: args
                .iter()
                .map(|arg| without_credentials(&arg.to_string_lossy()))
                .collect(),
            code: output.status.code(),
            stdout: without_credentials(lossy(&output.stdout).trim()),
            stderr: without_credentials(lossy(&output.stderr).trim()),
        }
    }

    pub(crate) fn into_error(self, conflicts: impl FnOnce(&str) -> Vec<String>) -> Error {
        let text = format!("{}\n{}", self.stderr, self.stdout);
        if contains_any(&text, NOT_A_REPOSITORY) {
            return Error::NotARepository { path: self.dir };
        }
        if contains_any(&self.stderr, IDENTITY_UNKNOWN) {
            return Error::IdentityUnknown;
        }
        if contains_any(&text, HOST_KEY_CHANGED) {
            return Error::HostKeyChanged;
        }
        if contains_any(&text, HOST_KEY_UNKNOWN) {
            return Error::HostKeyUnknown;
        }
        if contains_any(&text, SSH_KEY_REJECTED) {
            return Error::SshKeyRejected;
        }
        if contains_any(&text, AUTHENTICATION_FAILED) {
            return Error::AuthenticationFailed;
        }
        if let Some(reason) = rejection(&self.stderr) {
            return if reason == STALE_LEASE {
                Error::RemoteChanged
            } else {
                Error::Rejected { reason }
            };
        }
        let paths = conflicts(&text);
        if !paths.is_empty() {
            return if command_name(&self.args) == Some(STASH) {
                Error::StashConflict { paths }
            } else {
                Error::Conflict { paths }
            };
        }
        if contains_any(&text, UNCOMMITTED_CHANGES) {
            return Error::UncommittedChanges;
        }
        if contains_any(&text, NOTHING_TO_COMMIT) {
            return Error::NothingToCommit;
        }
        Error::GitFailed {
            args: self.args,
            code: self.code,
            stderr: self.stderr,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Integration {
    unmerged: Vec<String>,
    operation: Option<Operation>,
    head: Option<HeadState>,
    stash: Option<CommitId>,
}

impl Repository {
    pub(crate) fn command_dir(&self) -> PathBuf {
        let repo = self.gix();
        repo.workdir()
            .unwrap_or_else(|| repo.git_dir())
            .to_path_buf()
    }

    pub(crate) fn write_git<I, S>(&self, args: I) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.write_git_with_input(args, None)
    }

    pub(crate) fn write_git_to_paths<S: AsRef<str>>(
        &self,
        command: &[&str],
        paths: &[S],
    ) -> Result<()> {
        let paths: Vec<&str> = paths.iter().map(AsRef::as_ref).collect();
        let args = command.iter().chain(PATHS_FROM_INPUT);
        self.write_git_with_input(args, Some(paths.join("\0").as_bytes()))?;
        Ok(())
    }

    pub(crate) fn write_git_in_groups<S: AsRef<str>>(
        &self,
        command: &[&str],
        paths: &[S],
    ) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        for group in path_groups(paths) {
            output.extend(self.write_git(path_args(command, group))?);
        }
        Ok(output)
    }

    pub(crate) fn write_git_with_input<I, S>(
        &self,
        args: I,
        input: Option<&[u8]>,
    ) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let dir = self.command_dir();
        let args: Vec<OsString> = args
            .into_iter()
            .map(|arg| arg.as_ref().to_os_string())
            .collect();
        let name = command_name(&args).unwrap_or_default().to_owned();
        let integrates = INTEGRATION_COMMANDS.contains(&name.as_str());
        let waits_for_index = integrates || INDEX_COMMANDS.contains(&name.as_str());
        let before = integrates.then(|| self.integration());
        let lock = self.gix().git_dir().join(INDEX_LOCK);
        let was_locked = lock.exists();
        let mut retries = 0;
        let output = loop {
            let mut command = self.cli().command(&dir);
            command.env("GIT_EDITOR", "true").args(&args);
            let output = match run_with_input(command, input, self.cancel()) {
                Err(Error::Cancelled) if !was_locked && lock.exists() => {
                    return Err(Error::CancelledWithLock { path: lock });
                }
                output => output?,
            };
            let retry = waits_for_index
                && retries < INDEX_LOCK_RETRIES
                && index_was_locked(&output)
                && before
                    .as_ref()
                    .is_none_or(|before| *before == self.integration());
            if !retry {
                break output;
            }
            retries += 1;
            std::thread::sleep(INDEX_LOCK_DELAY);
        };
        if output.status.success() {
            return Ok(output.stdout);
        }
        let failure = Failure::new(dir, &args, &output);
        Err(failure.into_error(|text| match &before {
            Some(before) => self.new_conflicts(&before.unmerged, text),
            None => Vec::new(),
        }))
    }

    fn integration(&self) -> Integration {
        Integration {
            unmerged: self.unmerged_paths().unwrap_or_default(),
            operation: self.info().ok().map(|info| info.operation),
            head: self.head_state().ok(),
            stash: self.ref_target(STASH_REF).ok().flatten(),
        }
    }

    fn new_conflicts(&self, before: &[String], text: &str) -> Vec<String> {
        let paths = self.unmerged_paths().unwrap_or_default();
        if paths == before && !text.contains(CONFLICT_MARKER) {
            return Vec::new();
        }
        paths
    }

    pub(crate) fn unmerged_paths(&self) -> Result<Vec<String>> {
        let work_dir = self.work_dir()?;
        let output = self
            .cli()
            .run(&work_dir, ["diff", "--name-only", "--diff-filter=U", "-z"])?;
        Ok(split_nul(&output))
    }
}

fn path_groups<S: AsRef<str>>(paths: &[S]) -> Vec<&[S]> {
    let mut groups = Vec::new();
    let mut start = 0;
    let mut bytes = 0;
    for (index, path) in paths.iter().enumerate() {
        let length = path.as_ref().len() + 1;
        if index > start && bytes + length > PATH_GROUP_BYTES {
            groups.push(&paths[start..index]);
            start = index;
            bytes = 0;
        }
        bytes += length;
    }
    if start < paths.len() {
        groups.push(&paths[start..]);
    }
    groups
}

fn path_args<S: AsRef<str>>(prefix: &[&str], paths: &[S]) -> Vec<String> {
    prefix
        .iter()
        .map(|arg| (*arg).to_owned())
        .chain(["--".to_owned()])
        .chain(paths.iter().map(|path| path.as_ref().to_owned()))
        .collect()
}

pub(crate) fn split_nul(output: &[u8]) -> Vec<String> {
    output
        .split(|byte| *byte == 0)
        .filter(|item| !item.is_empty())
        .map(lossy)
        .collect()
}

pub(crate) fn run_with_input(
    mut command: Command,
    input: Option<&[u8]>,
    cancel: Option<&CancelFlag>,
) -> Result<Output> {
    if cancel.is_some_and(CancelFlag::is_cancelled) {
        return Err(Error::Cancelled);
    }
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    if cancel.is_some() {
        isolate(&mut command);
    }
    let mut child = command.spawn()?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let finished = AtomicBool::new(false);
    let (stdout, stderr) = std::thread::scope(|scope| {
        let killer = cancel.map(|cancel| {
            let child = &mut child;
            let finished = &finished;
            scope.spawn(move || kill_when_cancelled(child, cancel, finished))
        });
        scope.spawn(move || {
            if let (Some(mut stdin), Some(input)) = (stdin, input) {
                stdin.write_all(input).ok();
            }
        });
        let errors = scope.spawn(move || read_all(stderr));
        let stdout = read_all(stdout);
        let stderr = errors
            .join()
            .unwrap_or_else(|_| Err(std::io::Error::other("stderr reader panicked")));
        finished.store(true, Ordering::SeqCst);
        if let Some(killer) = killer {
            killer.thread().unpark();
        }
        (stdout, stderr)
    });
    let status = child.wait()?;
    if !status.success() && cancel.is_some_and(CancelFlag::is_cancelled) {
        return Err(Error::Cancelled);
    }
    Ok(Output {
        status,
        stdout: stdout?,
        stderr: stderr?,
    })
}

fn read_all(source: Option<impl Read>) -> std::io::Result<Vec<u8>> {
    let mut buffer = Vec::new();
    if let Some(mut source) = source {
        source.read_to_end(&mut buffer)?;
    }
    Ok(buffer)
}

fn index_was_locked(output: &Output) -> bool {
    !output.status.success() && lossy(&output.stderr).contains(INDEX_LOCKED)
}

fn command_name<S: AsRef<OsStr>>(args: &[S]) -> Option<&str> {
    args.iter()
        .filter_map(|arg| arg.as_ref().to_str())
        .find(|arg| !arg.starts_with('-'))
}

fn contains_any(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| text.contains(needle))
}

fn rejection(stderr: &str) -> Option<String> {
    let line = stderr
        .lines()
        .find(|line| REJECTED_MARKERS.iter().any(|marker| line.contains(marker)));
    if let Some(line) = line {
        let line = line.trim();
        let reason = line
            .rfind('(')
            .filter(|_| line.ends_with(')'))
            .map(|start| line[start + 1..line.len() - 1].to_owned());
        return Some(reason.unwrap_or_else(|| line.to_owned()));
    }
    stderr
        .lines()
        .find(|line| line.contains(PUSH_FAILED))
        .map(|line| line.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(stdout: &str, stderr: &str) -> Failure {
        Failure {
            dir: PathBuf::from("repo"),
            args: vec!["push".to_owned()],
            code: Some(1),
            stdout: stdout.to_owned(),
            stderr: stderr.to_owned(),
        }
    }

    fn classify(stdout: &str, stderr: &str) -> Error {
        failure(stdout, stderr).into_error(|_| Vec::new())
    }

    #[test]
    fn classifies_rejected_pushes() {
        let error = classify(
            "",
            "To ../origin\n ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs to '../origin'",
        );
        assert!(matches!(error, Error::Rejected { reason } if reason == "fetch first"));
        let error = classify(
            "",
            " ! [remote rejected] main -> main (pre-receive hook declined)",
        );
        assert!(
            matches!(error, Error::Rejected { reason } if reason == "pre-receive hook declined")
        );
        let error = classify("", " ! [rejected]        main -> main (stale info)");
        assert!(matches!(error, Error::RemoteChanged));
    }

    #[test]
    fn classifies_authentication_failures() {
        for stderr in [
            "fatal: Authentication failed for 'https://github.com/a/b.git/'",
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
        ] {
            assert!(matches!(classify("", stderr), Error::AuthenticationFailed));
        }
    }

    #[test]
    fn classifies_ssh_failures() {
        assert!(matches!(
            classify(
                "",
                "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository."
            ),
            Error::SshKeyRejected
        ));
        assert!(matches!(
            classify("", "Host key verification failed.\nfatal: Could not read"),
            Error::HostKeyUnknown
        ));
        assert!(matches!(
            classify(
                "",
                "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed."
            ),
            Error::HostKeyChanged
        ));
    }

    #[test]
    fn classifies_uncommitted_changes() {
        let error = classify(
            "",
            "error: Your local changes to the following files would be overwritten by checkout:\n\ta.txt\nPlease commit your changes or stash them before you switch branches.",
        );
        assert!(matches!(error, Error::UncommittedChanges));
        let error = classify("", "error: cannot rebase: You have unstaged changes.");
        assert!(matches!(error, Error::UncommittedChanges));
    }

    #[test]
    fn classifies_a_missing_name_and_email() {
        let error = classify(
            "",
            "Author identity unknown\n\n*** Please tell me who you are.\n\nfatal: unable to auto-detect email address (got 'dana@pc.(none)')",
        );
        assert!(matches!(error, Error::IdentityUnknown));
    }

    #[test]
    fn classifies_nothing_to_commit() {
        let error = classify("On branch main\nnothing to commit, working tree clean", "");
        assert!(matches!(error, Error::NothingToCommit));
    }

    #[test]
    fn prefers_conflicts_reported_by_the_index() {
        let error = failure("CONFLICT (content): Merge conflict in a.txt", "")
            .into_error(|_| vec!["a.txt".to_owned()]);
        assert!(matches!(error, Error::Conflict { paths } if paths == ["a.txt"]));
    }

    #[test]
    fn stash_conflicts_have_their_own_error() {
        let mut failure = failure("CONFLICT (content): Merge conflict in a.txt", "");
        failure.args = vec!["stash".to_owned(), "pop".to_owned()];
        let error = failure.into_error(|_| vec!["a.txt".to_owned()]);
        assert!(matches!(error, Error::StashConflict { paths } if paths == ["a.txt"]));
    }

    #[test]
    fn command_names_skip_leading_options() {
        assert_eq!(
            command_name(&["--no-literal-pathspecs", "stash", "push"]),
            Some("stash")
        );
        assert_eq!(command_name(&["merge", "--abort"]), Some("merge"));
        assert_eq!(command_name::<&str>(&[]), None);
    }

    #[test]
    fn classifies_missing_repositories() {
        let error = classify(
            "",
            "fatal: not a git repository (or any of the parent directories): .git",
        );
        assert!(matches!(error, Error::NotARepository { .. }));
    }

    #[test]
    fn falls_back_to_git_failed() {
        match classify("", "fatal: bad revision") {
            Error::GitFailed { args, code, stderr } => {
                assert_eq!(args, ["push"]);
                assert_eq!(code, Some(1));
                assert_eq!(stderr, "fatal: bad revision");
            }
            other => panic!("unexpected error {other:?}"),
        }
    }

    #[test]
    fn groups_keep_every_path_once_and_in_order() {
        let long = "x".repeat(PATH_GROUP_BYTES + 1);
        let mut paths: Vec<String> = (0..2_000).map(|n| format!("folder/file-{n}.txt")).collect();
        paths.insert(700, long.clone());
        let groups = path_groups(&paths);
        assert_eq!(groups.concat(), paths);
        assert!(groups.iter().any(|group| *group == [long.clone()]));
        assert!(groups.iter().all(|group| {
            group.len() == 1
                || group.iter().map(|path| path.len() + 1).sum::<usize>() <= PATH_GROUP_BYTES
        }));
        assert!(path_groups::<&str>(&[]).is_empty());
    }

    #[test]
    fn builds_path_arguments() {
        assert_eq!(
            path_args(&["add", "-A"], &["a.txt", "-b"]),
            ["add", "-A", "--", "a.txt", "-b"]
        );
    }
}
