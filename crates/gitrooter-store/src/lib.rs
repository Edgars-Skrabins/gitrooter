mod accounts;
mod document;
mod error;
mod location;
mod paths;
mod registry;
mod rgb_color;
mod settings;
mod window_state;

pub use accounts::{AccountAccess, AccountEntry, AccountList};
pub use document::{CorruptFile, Loaded};
pub use error::{Error, Result};
pub use paths::StorePaths;
pub use registry::{AddedRepository, RepositoryEntry, RepositoryPreferences, RepositoryRegistry};
pub use rgb_color::{ParseColorError, RgbColor};
pub use settings::{
    CodeFontPreference, DiffColors, DiffStyle, MAX_CORNER_RADIUS, MAX_FONT_SIZE, MIN_FONT_SIZE,
    PalettePreference, Settings, ThemePreference, default_clone_root,
};
pub use window_state::{
    AmendDraft, CommitMessage, ConflictChoice, ConflictDraft, RepositoryTab, WindowPosition,
    WindowSize, WindowState, WindowStates, WorktreeDiffMode,
};
