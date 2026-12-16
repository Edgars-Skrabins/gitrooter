#[derive(Debug, thiserror::Error)]
pub enum CloneError {
    #[error("the clone was cancelled")]
    Cancelled,
    #[error("{0} does not name a repository")]
    InvalidUrl(String),
    #[error(transparent)]
    Git(gitrooter_git::Error),
    #[error(transparent)]
    Store(#[from] gitrooter_store::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("the clone task stopped unexpectedly: {0}")]
    Task(#[from] tokio::task::JoinError),
}

impl From<gitrooter_git::Error> for CloneError {
    fn from(error: gitrooter_git::Error) -> Self {
        match error {
            gitrooter_git::Error::Cancelled => Self::Cancelled,
            error => Self::Git(error),
        }
    }
}
