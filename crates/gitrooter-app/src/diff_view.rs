mod decorations;
#[cfg(test)]
mod fixtures;
mod highlight;
mod inline_changes;
mod location;
mod pairing;

pub use decorations::{HunkDecorations, LineDecoration, decorate_file, decorate_hunk};
pub use highlight::{HighlightSpan, Highlighter, TokenKind};
pub use inline_changes::{InlineChanges, hunk_inline_changes, inline_changes};
pub use location::{HunkRef, LineRef};
