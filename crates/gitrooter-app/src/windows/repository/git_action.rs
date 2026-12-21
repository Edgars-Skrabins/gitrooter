use std::cell::{Cell, OnceCell};
use std::sync::{Arc, MutexGuard};

use gitrooter_git::{
    CancelFlag, CommitId, Error, HeadState, HttpsCredential, Operation, Progress, Remote,
    Repository, Result,
};
use gitrooter_github::{GitHubAuth, SecretToken};
use tokio::sync::mpsc::UnboundedSender;

use crate::clone_service::credential_for;
use crate::windows::repository::action_queue::{ActionQueue, ActionTurn};
use crate::windows::repository::auto_fetch::NetworkLock;
use crate::windows::repository::title::operation_label;

pub struct GitActionContext {
    repository: Repository,
    cancel: CancelFlag,
    github: Arc<GitHubAuth>,
    remotes: Vec<Remote>,
    network: NetworkLock,
    actions: ActionQueue,
    turn: Cell<Option<ActionTurn>>,
    token: OnceCell<Option<SecretToken>>,
    credential: OnceCell<Option<HttpsCredential>>,
    progress: UnboundedSender<Progress>,
}

impl GitActionContext {
    pub(super) fn new(
        repository: Repository,
        cancel: CancelFlag,
        github: Arc<GitHubAuth>,
        remotes: Vec<Remote>,
        network: NetworkLock,
        actions: ActionQueue,
        progress: UnboundedSender<Progress>,
    ) -> GitActionContext {
        GitActionContext {
            repository,
            cancel,
            github,
            remotes,
            network,
            actions,
            turn: Cell::new(None),
            token: OnceCell::new(),
            credential: OnceCell::new(),
            progress,
        }
    }

    pub fn repository(&self) -> &Repository {
        &self.repository
    }

    pub(super) fn wait_for_turn(&self, turn: ActionTurn) -> Result<()> {
        if !turn.wait(&self.cancel) {
            return Err(Error::Cancelled);
        }
        self.turn.set(Some(turn));
        Ok(())
    }

    pub fn take_turn(&self) -> Result<()> {
        self.turn.take();
        self.wait_for_turn(self.actions.reserve())
    }

    pub fn network_guard(&self) -> Result<MutexGuard<'_, ()>> {
        self.turn.take();
        self.network.acquire(&self.cancel).ok_or(Error::Cancelled)
    }

    pub fn try_network_guard(&self) -> Option<MutexGuard<'_, ()>> {
        self.network.try_acquire_background(&self.cancel)
    }

    pub fn credential(&self) -> Option<&HttpsCredential> {
        self.credential
            .get_or_init(|| remote_credential(&self.remotes, None, self.token()))
            .as_ref()
    }

    pub fn credential_for_remote(&self, remote: &str) -> Option<HttpsCredential> {
        remote_credential(&self.remotes, Some(remote), self.token())
    }

    fn token(&self) -> Option<&SecretToken> {
        self.token
            .get_or_init(|| match self.github.token() {
                Ok(token) => token,
                Err(error) => {
                    tracing::warn!(%error, "could not read the GitHub token");
                    None
                }
            })
            .as_ref()
    }

    pub fn report(&self, progress: Progress) {
        let _ = self.progress.send(progress);
    }

    pub fn reporter(&self) -> impl FnMut(Progress) + '_ {
        |progress| self.report(progress)
    }
}

fn remote_credential(
    remotes: &[Remote],
    remote: Option<&str>,
    token: Option<&SecretToken>,
) -> Option<HttpsCredential> {
    remotes
        .iter()
        .filter(|candidate| remote.is_none_or(|name| candidate.name == name))
        .flat_map(|candidate| {
            [
                candidate.push_url.as_deref(),
                candidate.fetch_url.as_deref(),
            ]
        })
        .flatten()
        .find_map(|url| credential_for(url, token))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureNotice {
    pub title: String,
    pub message: String,
    pub details: String,
}

pub fn failure_titles(label: &str) -> [String; 3] {
    [
        format!("{label} failed"),
        format!("{label} cancelled"),
        format!("{label} stopped on conflicts"),
    ]
}

pub fn failure_notice(label: &str, error: &Error) -> FailureNotice {
    let [failed, cancelled, conflicted] = failure_titles(label);
    let title = match error {
        Error::Cancelled | Error::CancelledWithLock { .. } => cancelled,
        Error::Conflict { .. } | Error::StashConflict { .. } => conflicted,
        Error::StashBranchIncomplete { .. } => "Branch created without all changes".to_owned(),
        _ => failed,
    };
    let (message, details) = match error {
        Error::GitFailed { stderr, .. } => {
            let summary = stderr
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(|line| {
                    line.trim_start_matches("fatal:")
                        .trim_start_matches("error:")
                        .trim()
                        .to_owned()
                })
                .unwrap_or_else(|| error.to_string());
            (summary, stderr.trim().to_owned())
        }
        Error::Conflict { paths } => (
            "Resolve the conflicts, then continue or abort.".to_owned(),
            paths.join("\n"),
        ),
        Error::StashConflict { paths } => (
            "The stashed changes were applied, but some of them conflict with your files. Resolve the conflicts in Changes. The stash is kept; drop it when you no longer need it.".to_owned(),
            paths.join("\n"),
        ),
        Error::ChangesInStash { stash, cause } => {
            let cause = failure_notice(label, cause);
            (
                format!(
                    "{} Your changes could not be put back; they are in the stash “{stash}”.",
                    sentence(&cause.message)
                ),
                cause.details,
            )
        }
        Error::StashBranchIncomplete { branch, cause } => {
            let cause = failure_notice(label, cause);
            (
                format!(
                    "{branch} was created and is checked out, but the stash could not be applied completely. The stash is kept. {}",
                    sentence(&cause.message)
                ),
                cause.details,
            )
        }
        Error::UncommittedChanges => (
            "Uncommitted changes or untracked files would be overwritten. Commit, stash or move them, then try again.".to_owned(),
            String::new(),
        ),
        Error::HeadChanged { expected, actual } => (head_changed(label, expected, actual), String::new()),
        Error::OperationChanged { actual, .. } => (operation_changed(label, *actual), String::new()),
        Error::BranchInUse { branch, path } => (
            format!("{branch} is in use in {}. Switch that worktree to another branch or finish its rebase or bisect first.", path.display()),
            String::new(),
        ),
        Error::Cancelled => (
            "Git was stopped. Anything it had finished before that is kept.".to_owned(),
            String::new(),
        ),
        Error::CancelledWithLock { path } => (
            format!(
                "Git was stopped and left {} behind, which blocks further changes. Delete that file once no other Git command is running in this repository.",
                path.display()
            ),
            String::new(),
        ),
        Error::RemoteChanged => (
            "The branch on the remote has commits this repository has not seen, or it was moved or deleted there. Fetch, look at the changes and try again. Nothing was changed on the remote.".to_owned(),
            String::new(),
        ),
        Error::RefMoved { name, expected, actual } => (ref_moved(name, expected.as_ref(), actual.as_ref()), String::new()),
        Error::StashChanged { .. } => (
            "The stash list changed since it was shown, for example because another tool or agent stashed or dropped something. The list has been refreshed; check the stash and try again.".to_owned(),
            String::new(),
        ),
        Error::AuthenticationFailed => (
            "Authentication with the remote failed. Sign in to GitHub from the launcher for HTTPS remotes on github.com.".to_owned(),
            String::new(),
        ),
        other => (sentence(&other.to_string()), String::new()),
    };
    FailureNotice {
        title,
        message,
        details,
    }
}

fn head_changed(label: &str, expected: &HeadState, actual: &HeadState) -> String {
    let action = label.to_lowercase();
    if expected.branch != actual.branch || expected.branch.is_none() {
        return format!(
            "{expected} was checked out when you chose to {action}; you're now on {actual}. Your files were not changed."
        );
    }
    let now = actual.commit.as_ref().map_or_else(
        || "has no commits now".to_owned(),
        |commit| format!("is now at {}", commit.short()),
    );
    format!(
        "{expected} moved after you chose to {action} and {now}. Your files were not changed; check the new commits and try again."
    )
}

fn ref_moved(name: &str, expected: Option<&CommitId>, actual: Option<&CommitId>) -> String {
    let Some(actual) = actual else {
        return format!("{name} no longer exists. Nothing was changed.");
    };
    let now = match expected {
        Some(expected) => format!("from {} to {}", expected.short(), actual.short()),
        None => format!("to {}", actual.short()),
    };
    format!(
        "{name} moved {now} while you were looking at it. Nothing was changed; check it and try again."
    )
}

fn operation_changed(label: &str, actual: Operation) -> String {
    let action = label.to_lowercase();
    let now = match actual {
        Operation::None => "it is no longer in progress".to_owned(),
        other => format!(
            "a {} is in progress now",
            operation_label(other).to_lowercase()
        ),
    };
    format!("You chose to {action}, but {now}. Nothing was changed.")
}

fn sentence(text: &str) -> String {
    let mut characters = text.chars();
    let Some(first) = characters.next() else {
        return String::new();
    };
    let mut sentence: String = first.to_uppercase().chain(characters).collect();
    if !sentence.ends_with('.') {
        sentence.push('.');
    }
    sentence
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_failures_show_the_first_stderr_line_and_keep_the_rest_as_details() {
        let error = Error::GitFailed {
            args: vec!["pull".to_owned()],
            code: Some(1),
            stderr: "\nfatal: no upstream configured\nhint: set one\n".to_owned(),
        };
        assert_eq!(
            failure_notice("Pull", &error),
            FailureNotice {
                title: "Pull failed".to_owned(),
                message: "no upstream configured".to_owned(),
                details: "fatal: no upstream configured\nhint: set one".to_owned(),
            }
        );
    }

    #[test]
    fn conflicts_list_their_paths() {
        let error = Error::Conflict {
            paths: vec!["a.txt".to_owned(), "b.txt".to_owned()],
        };
        let notice = failure_notice("Merge", &error);
        assert_eq!(notice.title, "Merge stopped on conflicts");
        assert_eq!(notice.details, "a.txt\nb.txt");
        assert!(notice.message.contains("continue or abort"));
    }

    fn head(branch: Option<&str>, digit: char) -> HeadState {
        HeadState {
            branch: branch.map(str::to_owned),
            commit: Some(digit.to_string().repeat(40).parse().unwrap()),
        }
    }

    #[test]
    fn a_changed_checkout_names_both_branches() {
        let error = Error::HeadChanged {
            expected: Box::new(head(Some("main"), 'a')),
            actual: Box::new(head(Some("feat"), 'b')),
        };
        assert_eq!(
            failure_notice("Pull", &error).message,
            "main was checked out when you chose to pull; you're now on feat. Your files were not changed."
        );
        let error = Error::HeadChanged {
            expected: Box::new(head(Some("main"), 'a')),
            actual: Box::new(head(Some("main"), 'b')),
        };
        let message = failure_notice("Hard reset", &error).message;
        assert!(
            message.starts_with("main moved after you chose to hard reset and is now at bbbbbbb."),
            "{message}"
        );
        let error = Error::HeadChanged {
            expected: Box::new(head(None, 'a')),
            actual: Box::new(head(None, 'b')),
        };
        let message = failure_notice("Merge", &error).message;
        assert!(message.contains("a detached HEAD at aaaaaaa"), "{message}");
        assert!(message.contains("a detached HEAD at bbbbbbb"), "{message}");
    }

    #[test]
    fn cancelled_actions_are_not_called_failures() {
        assert_eq!(
            failure_notice("Fetch", &Error::Cancelled).title,
            "Fetch cancelled"
        );
        let error = Error::CancelledWithLock {
            path: "repo/.git/index.lock".into(),
        };
        let notice = failure_notice("Commit", &error);
        assert_eq!(notice.title, "Commit cancelled");
        assert!(notice.message.contains("index.lock"));
    }

    #[test]
    fn moved_refs_show_both_commits() {
        let error = Error::RefMoved {
            name: "origin/main".to_owned(),
            expected: Some("a".repeat(40).parse().unwrap()),
            actual: Some("b".repeat(40).parse().unwrap()),
        };
        let message = failure_notice("Push", &error).message;
        assert!(
            message.starts_with("origin/main moved from aaaaaaa to bbbbbbb"),
            "{message}"
        );
        let message = failure_notice("Push", &Error::RemoteChanged).message;
        assert!(message.contains("Fetch"), "{message}");
    }

    #[test]
    fn a_changed_operation_says_what_is_in_progress() {
        let message = |actual| {
            let error = Error::OperationChanged {
                expected: Operation::Merge,
                actual,
            };
            failure_notice("Abort merge", &error).message
        };
        assert_eq!(
            message(Operation::None),
            "You chose to abort merge, but it is no longer in progress. Nothing was changed."
        );
        assert!(message(Operation::Rebase).contains("a rebase is in progress now"));
    }

    #[test]
    fn stash_conflicts_do_not_mention_continuing() {
        let error = Error::StashConflict {
            paths: vec!["a.txt".to_owned()],
        };
        let notice = failure_notice("Pop stash", &error);
        assert_eq!(notice.title, "Pop stash stopped on conflicts");
        assert_eq!(notice.details, "a.txt");
        assert!(notice.message.contains("The stash is kept"));
        assert!(!notice.message.contains("abort"));
    }

    #[test]
    fn changes_left_in_a_stash_are_named_with_the_cause() {
        let cause = || {
            Box::new(Error::GitFailed {
                args: vec!["switch".to_owned()],
                code: Some(128),
                stderr: "fatal: invalid reference: feat".to_owned(),
            })
        };
        let error = Error::ChangesInStash {
            stash: "Before checking out feat".to_owned(),
            cause: cause(),
        };
        let notice = failure_notice("Check out", &error);
        assert_eq!(notice.title, "Check out failed");
        assert_eq!(
            notice.message,
            "Invalid reference: feat. Your changes could not be put back; they are in the stash “Before checking out feat”."
        );
        let error = Error::StashBranchIncomplete {
            branch: "feat".to_owned(),
            cause: cause(),
        };
        let notice = failure_notice("Create branch from stash", &error);
        assert_eq!(notice.title, "Branch created without all changes");
        assert!(notice.message.contains("The stash is kept"));
    }

    #[test]
    fn blocked_actions_explain_what_to_do_with_local_changes() {
        let notice = failure_notice("Pull", &Error::UncommittedChanges);
        assert!(notice.message.contains("untracked files"));
        assert!(notice.message.contains("Commit, stash or move them"));
    }

    #[test]
    fn other_errors_become_sentences() {
        let notice = failure_notice("Stash", &Error::NothingToCommit);
        assert_eq!(notice.message, "There is nothing to commit.");
        assert!(notice.details.is_empty());
        assert_eq!(sentence(""), "");
    }

    fn remote(name: &str, fetch_url: &str, push_url: Option<&str>) -> Remote {
        Remote {
            name: name.to_owned(),
            fetch_url: Some(fetch_url.to_owned()),
            push_url: push_url.map(str::to_owned),
            has_own_push_url: push_url.is_some(),
        }
    }

    #[test]
    fn credentials_follow_the_target_remote() {
        let token = SecretToken::new("gho_secret".to_owned());
        let remotes = [
            remote("corp", "https://git.example.com/o/r.git", None),
            remote(
                "origin",
                "git@github.com:o/r.git",
                Some("https://github.com/o/r.git"),
            ),
        ];
        assert_eq!(
            remote_credential(&remotes, Some("corp"), Some(&token)),
            None
        );
        let origin = remote_credential(&remotes, Some("origin"), Some(&token)).unwrap();
        assert_eq!(origin.host(), "github.com");
        assert_eq!(origin.token(), "gho_secret");
        assert!(remote_credential(&remotes, None, Some(&token)).is_some());
        assert_eq!(remote_credential(&remotes, Some("origin"), None), None);
        assert_eq!(
            remote_credential(&remotes, Some("gone"), Some(&token)),
            None
        );
    }

    #[test]
    fn changed_stashes_explain_the_refresh() {
        let notice = failure_notice("Pop stash", &Error::StashChanged { index: 2 });
        assert_eq!(notice.title, "Pop stash failed");
        assert!(notice.message.contains("refreshed"));
    }

    #[test]
    fn authentication_failures_point_to_github_sign_in() {
        let notice = failure_notice("Push", &Error::AuthenticationFailed);
        assert!(notice.message.contains("Sign in to GitHub"));
    }
}
