mod controller;
mod decoration_worker;
mod decorations;
#[cfg(test)]
mod fixtures;
mod highlight;
mod inline_changes;
mod line_endings;
mod line_limit;
mod location;
mod model;
mod pairing;
mod patch;
mod selection;
mod slint_model;

pub use controller::{DiffSummary, DiffViewController};
pub use decoration_worker::{DecoratedHunk, DecorationWorker, highlight_lines};
pub use decorations::{HunkDecorations, LineDecoration, decorate_file, decorate_hunk};
pub use highlight::{HighlightSpan, Highlighter, TokenKind};
pub use inline_changes::{InlineChanges, hunk_inline_changes, inline_changes};
pub use line_endings::{LineEndingChange, LineEndingDirection};
pub use location::{HunkRef, LineRef};
pub use model::{DiffLayout, DiffModel, DiffRow, FileEntry};
pub use patch::{PatchDirection, PatchError, build_patch, hunk_patch};
pub use selection::LineSelection;
pub use slint_model::{DiffRows, display_line, line_columns, view_file, view_row, view_syntax};
