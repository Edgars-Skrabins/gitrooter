use std::path::PathBuf;

use crate::{CommitId, HeadState, Operation};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the git executable was not found")]
    GitNotFound,
    #[error("git {version} is not supported, version 2.40 or newer is required")]
    UnsupportedGitVersion { version: String },
    #[error("{} is not a git repository", path.display())]
    NotARepository { path: PathBuf },
    #[error("{} is not a worktree of this repository", path.display())]
    NotAWorktree { path: PathBuf },
    #[error("the repository has no working tree")]
    NoWorkingTree,
    #[error("{revision} does not name a commit")]
    InvalidRevision { revision: String },
    #[error("{name:?} is not a valid branch, tag or revision name")]
    InvalidRefName { name: String },
    #[error("stash {index} changed since it was listed, refresh and try again")]
    StashChanged { index: usize },
    #[error("git {} failed with code {code:?}: {stderr}", args.join(" "))]
    GitFailed {
        args: Vec<String>,
        code: Option<i32>,
        stderr: String,
    },
    #[error("the operation stopped on conflicts in {}", paths.join(", "))]
    Conflict { paths: Vec<String> },
    #[error("the stashed changes conflict with {}", paths.join(", "))]
    StashConflict { paths: Vec<String> },
    #[error("the local changes that were put aside conflict with {}", paths.join(", "))]
    AutostashConflict { paths: Vec<String> },
    #[error("{cause}, and the stashed changes stay in the stash {stash:?}")]
    ChangesInStash { stash: String, cause: Box<Error> },
    #[error("{branch} was created, but the stash was not applied: {cause}")]
    StashBranchIncomplete { branch: String, cause: Box<Error> },
    #[error("local changes would be overwritten, commit or stash them first")]
    UncommittedChanges,
    #[error(
        "authentication with the remote failed, sign in to GitHub with an access token or use an SSH address"
    )]
    AuthenticationFailed,
    #[error(
        "the server did not accept your SSH key, check that its public key is added to your account and that the passphrase was right"
    )]
    SshKeyRejected,
    #[error(
        "this server is not trusted by SSH yet, fetch again and accept its fingerprint, or connect once in a terminal"
    )]
    HostKeyUnknown,
    #[error(
        "the server's SSH identity changed since you last connected, find out why before you trust it again"
    )]
    HostKeyChanged,
    #[error("the remote rejected the update: {reason}")]
    Rejected { reason: String },
    #[error("the branch on the remote has changed since it was last fetched")]
    RemoteChanged,
    #[error("{name} {}", moved(.expected.as_ref(), .actual.as_ref()))]
    RefMoved {
        name: String,
        expected: Option<CommitId>,
        actual: Option<CommitId>,
    },
    #[error("{branch} is checked out in {}", path.display())]
    BranchInUse { branch: String, path: PathBuf },
    #[error("Git does not know your name and email")]
    IdentityUnknown,
    #[error("there is nothing to commit")]
    NothingToCommit,
    #[error("the commit has no changes left, skip it or abort")]
    NothingLeft { operation: Operation },
    #[error(
        "the last commit changed from {} to {} since Amend was turned on, check the commit and try again",
        expected.short(),
        actual.short()
    )]
    HeadMoved {
        expected: CommitId,
        actual: CommitId,
    },
    #[error("{expected} was checked out when this was started, {actual} is checked out now")]
    HeadChanged {
        expected: Box<HeadState>,
        actual: Box<HeadState>,
    },
    #[error("the operation in progress changed since this was started")]
    OperationChanged {
        expected: Operation,
        actual: Operation,
    },
    #[error("{path} is a folder with its own Git repository")]
    NestedRepository { path: String },
    #[error(
        "{path} has its own Git repository, discard its changes there, or delete or move the folder yourself"
    )]
    CannotDiscardRepository { path: String },
    #[error(
        "{blocking} is in the place of {path} and holds files Git does not know, move it away first"
    )]
    InTheWay { path: String, blocking: String },
    #[error("{path} changed since its diff was loaded, review the diff again")]
    DiffChanged { path: String },
    #[error("{} is not the missing worktree {}, pick the folder it was moved to", found.display(), missing.display())]
    NotTheMissingWorktree { missing: PathBuf, found: PathBuf },
    #[error("{} is not missing anymore, refresh the worktree list", path.display())]
    WorktreeNotMissing { path: PathBuf },
    #[error("{} is still missing after the repair", path.display())]
    WorktreeStillMissing { path: PathBuf },
    #[error("nothing is staged for the current patch")]
    PatchNotStaged,
    #[error("the current patch does not fit the files")]
    PatchNotApplied,
    #[error("no merge, rebase, cherry-pick, revert or patch series is in progress")]
    NoOperationInProgress,
    #[error("the operation was cancelled")]
    Cancelled,
    #[error("the operation was cancelled, but its lock file {} is still there", path.display())]
    CancelledWithLock { path: PathBuf },
    #[error("credentials were given but no askpass program is configured")]
    AskpassNotConfigured,
    #[error("unexpected git output: {message}")]
    UnexpectedOutput { message: String },
    #[error(transparent)]
    Gix(#[from] gix::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

fn moved(expected: Option<&CommitId>, actual: Option<&CommitId>) -> String {
    match (expected, actual) {
        (Some(expected), Some(actual)) => {
            format!("moved from {} to {}", expected.short(), actual.short())
        }
        (None, Some(actual)) => format!("was created at {}", actual.short()),
        (_, None) => "no longer exists".to_owned(),
    }
}
