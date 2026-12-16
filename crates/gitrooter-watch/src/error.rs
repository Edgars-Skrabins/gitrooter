use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to access {}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to start the file watcher: {source}")]
    Start { source: notify::Error },
    #[error("failed to start the file watcher thread: {source}")]
    Thread { source: std::io::Error },
    #[error("failed to watch {}: {source}", path.display())]
    Watch {
        path: PathBuf,
        source: notify::Error,
    },
    #[error("{} is not watched", path.display())]
    NotWatched { path: PathBuf },
}

pub type Result<T> = std::result::Result<T, Error>;
