#[cfg(test)]
mod fixtures;
mod highlight;
mod inline_changes;
mod location;
mod pairing;

pub use highlight::{HighlightSpan, Highlighter, TokenKind};
pub use inline_changes::{InlineChanges, hunk_inline_changes, inline_changes};
pub use location::{HunkRef, LineRef};
