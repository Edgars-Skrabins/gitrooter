use std::path::PathBuf;

use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not determine the user's home directory")]
    NoHomeDirectory,
    #[error("failed to access {}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to serialize {}: {source}", path.display())]
    Serialize {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("{} has unsupported version {version}", path.display())]
    UnsupportedVersion { path: PathBuf, version: u64 },
    #[error("repository {0} is not registered")]
    RepositoryNotFound(Uuid),
    #[error("account {0} is not in the list")]
    AccountNotFound(Uuid),
}

pub type Result<T> = std::result::Result<T, Error>;
