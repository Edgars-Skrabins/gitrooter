use std::path::PathBuf;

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
    #[error("git {} failed with code {code:?}: {stderr}", args.join(" "))]
    GitFailed {
        args: Vec<String>,
        code: Option<i32>,
        stderr: String,
    },
    #[error("unexpected git output: {message}")]
    UnexpectedOutput { message: String },
    #[error(transparent)]
    Gix(#[from] gix::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
