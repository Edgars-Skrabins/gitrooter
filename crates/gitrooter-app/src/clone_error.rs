#[derive(Debug, thiserror::Error)]
pub enum CloneError {
    #[error("the clone was cancelled")]
    Cancelled,
    #[error("{0} does not name a repository")]
    InvalidUrl(String),
    #[error(transparent)]
    Git(gitrooter_git::Error),
    #[error("GitHub asked for a sign-in, but the saved token could not be read: {0}")]
    TokenUnreadable(String),
    #[error(transparent)]
    Store(#[from] gitrooter_store::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("the clone task stopped unexpectedly: {0}")]
    Task(#[from] tokio::task::JoinError),
}

impl CloneError {
    pub fn explained_by(self, unreadable_token: Option<String>) -> CloneError {
        match (self, unreadable_token) {
            (Self::Git(gitrooter_git::Error::AuthenticationFailed), Some(reason)) => {
                Self::TokenUnreadable(reason)
            }
            (error, _) => error,
        }
    }
}

impl From<gitrooter_git::Error> for CloneError {
    fn from(error: gitrooter_git::Error) -> Self {
        match error {
            gitrooter_git::Error::Cancelled => Self::Cancelled,
            error => Self::Git(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_tokens_explain_only_failed_sign_ins() {
        let reason = || Some("locked".to_owned());
        let failed = || CloneError::Git(gitrooter_git::Error::AuthenticationFailed);
        assert!(matches!(
            failed().explained_by(reason()),
            CloneError::TokenUnreadable(text) if text == "locked"
        ));
        assert!(matches!(
            failed().explained_by(None),
            CloneError::Git(gitrooter_git::Error::AuthenticationFailed)
        ));
        assert!(matches!(
            CloneError::Cancelled.explained_by(reason()),
            CloneError::Cancelled
        ));
    }
}
