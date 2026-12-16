#[cfg(test)]
mod fixtures;
mod inline_changes;
mod location;
mod pairing;

pub use inline_changes::{InlineChanges, hunk_inline_changes, inline_changes};
pub use location::{HunkRef, LineRef};
