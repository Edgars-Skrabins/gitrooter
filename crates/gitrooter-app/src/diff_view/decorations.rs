use std::ops::Range;

use gitrooter_git::{FileDiff, Hunk};

use crate::diff_view::{HighlightSpan, Highlighter, hunk_inline_changes};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LineDecoration {
    pub syntax: Vec<HighlightSpan>,
    pub changes: Vec<Range<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HunkDecorations {
    pub lines: Vec<LineDecoration>,
}

pub fn decorate_hunk(highlighter: &Highlighter, path: &str, hunk: &Hunk) -> HunkDecorations {
    let syntax = highlighter.highlight_hunk(path, hunk);
    let changes = hunk_inline_changes(hunk);
    HunkDecorations {
        lines: syntax
            .into_iter()
            .zip(changes)
            .map(|(syntax, changes)| LineDecoration { syntax, changes })
            .collect(),
    }
}

pub fn decorate_file(highlighter: &Highlighter, file: &FileDiff) -> Vec<HunkDecorations> {
    file.hunks
        .iter()
        .map(|hunk| decorate_hunk(highlighter, file.path(), hunk))
        .collect()
}

#[cfg(test)]
mod tests {
    use gitrooter_git::ChangeKind;

    use super::*;
    use crate::diff_view::TokenKind;
    use crate::diff_view::fixtures::{file, hunk};

    #[test]
    fn combines_syntax_and_inline_changes_per_line() {
        let file = file(
            "a.rs",
            ChangeKind::Modified,
            vec![
                hunk(1, 1, &[" let a = 1;", "-let b = 2;", "+let b = 3;"]),
                hunk(10, 10, &["+// new"]),
            ],
        );
        let decorations = decorate_file(&Highlighter::new(), &file);
        assert_eq!(decorations.len(), 2);
        assert_eq!(decorations[0].lines.len(), 3);
        assert!(decorations[0].lines[0].changes.is_empty());
        assert_eq!(decorations[0].lines[1].changes, vec![8..9]);
        assert_eq!(decorations[0].lines[2].changes, vec![8..9]);
        assert_eq!(decorations[0].lines[2].syntax[0].kind, TokenKind::Keyword);
        assert_eq!(
            decorations[1].lines[0].syntax,
            vec![HighlightSpan {
                range: 0..6,
                kind: TokenKind::Comment
            }]
        );
    }
}
