use std::time::SystemTime;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("GitHub sign-in is unavailable because this build has no OAuth client ID configured")]
    ClientIdNotConfigured,
    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),
    #[error("the GitHub sign-in code expired")]
    Expired,
    #[error("GitHub sign-in was denied")]
    AccessDenied,
    #[error("GitHub sign-in was cancelled")]
    Cancelled,
    #[error("the GitHub token is no longer valid")]
    Unauthorized,
    #[error("GitHub rate limit exceeded")]
    RateLimited { reset_at: Option<SystemTime> },
    #[error("keychain error: {0}")]
    Keychain(String),
    #[error("GitHub API error {status}: {message}")]
    Api { status: u16, message: String },
}

pub type Result<T> = std::result::Result<T, Error>;
