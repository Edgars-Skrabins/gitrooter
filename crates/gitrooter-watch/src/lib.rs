mod change_set;
mod coalescer;
mod error;
mod ignore_rules;
mod watch_paths;
mod watcher;

pub use change_set::ChangeSet;
pub use error::{Error, Result};
pub use file_id::FileId;
pub use watcher::{RepositoryWatcher, folder_id};
