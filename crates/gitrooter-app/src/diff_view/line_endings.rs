use std::collections::HashMap;
use std::ops::Range;

use gitrooter_git::{DiffLine, DiffLineKind, Hunk};

use crate::diff_view::pairing::{HunkBlock, hunk_blocks};

const CARRIAGE_RETURN: u8 = b'\r';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEndingDirection {
    ToLf,
    ToCrlf,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineEndingChange {
    pub only: bool,
    pub direction: LineEndingDirection,
}

impl LineEndingChange {
    pub fn text(self) -> String {
        let direction = match self.direction {
            LineEndingDirection::ToLf => "CRLF (Windows) is now LF (Unix)",
            LineEndingDirection::ToCrlf => "LF (Unix) is now CRLF (Windows)",
            LineEndingDirection::Both => "some LF is now CRLF and some CRLF is now LF",
        };
        if self.only {
            format!("Only the line endings differ: {direction}")
        } else {
            format!("Line endings changed too: {direction}")
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Lf,
    Crlf,
    Missing,
}

pub(crate) fn line_ending_change(hunk: &Hunk) -> Option<LineEndingChange> {
    let has_windows_ending = hunk
        .lines
        .iter()
        .any(|line| is_change(line) && line.raw.last() == Some(&CARRIAGE_RETURN));
    if !has_windows_ending {
        return None;
    }
    let (mut to_lf, mut to_crlf, mut only) = (false, false, true);
    for block in hunk_blocks(hunk) {
        let HunkBlock::Change { removed, added } = block else {
            continue;
        };
        let removed = endings(hunk, removed);
        let added = endings(hunk, added);
        only &= removed.len() == added.len()
            && removed
                .iter()
                .zip(&added)
                .all(|(old, new)| old.0 == new.0 && direction(old.1, new.1).is_some());
        let before: HashMap<&str, Ending> = removed.into_iter().collect();
        for (text, ending) in added {
            match before.get(text).and_then(|old| direction(*old, ending)) {
                Some(LineEndingDirection::ToLf) => to_lf = true,
                Some(LineEndingDirection::ToCrlf) => to_crlf = true,
                _ => {}
            }
        }
    }
    let direction = match (to_lf, to_crlf) {
        (false, false) => return None,
        (true, false) => LineEndingDirection::ToLf,
        (false, true) => LineEndingDirection::ToCrlf,
        (true, true) => LineEndingDirection::Both,
    };
    Some(LineEndingChange { only, direction })
}

fn direction(old: Ending, new: Ending) -> Option<LineEndingDirection> {
    match (old, new) {
        (Ending::Crlf, Ending::Lf) => Some(LineEndingDirection::ToLf),
        (Ending::Lf, Ending::Crlf) => Some(LineEndingDirection::ToCrlf),
        _ => None,
    }
}

fn endings(hunk: &Hunk, lines: Range<usize>) -> Vec<(&str, Ending)> {
    lines
        .filter(|index| is_change(&hunk.lines[*index]))
        .map(|index| {
            let line = &hunk.lines[index];
            let unterminated = hunk
                .lines
                .get(index + 1)
                .is_some_and(|next| next.kind == DiffLineKind::NoNewline);
            let ending = if unterminated {
                Ending::Missing
            } else if line.raw.last() == Some(&CARRIAGE_RETURN) {
                Ending::Crlf
            } else {
                Ending::Lf
            };
            (line.text.as_str(), ending)
        })
        .collect()
}

fn is_change(line: &DiffLine) -> bool {
    matches!(line.kind, DiffLineKind::Added | DiffLineKind::Removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_view::fixtures::hunk;

    fn change(lines: &[&str]) -> Option<LineEndingChange> {
        line_ending_change(&hunk(1, 1, lines))
    }

    fn expect(only: bool, direction: LineEndingDirection) -> Option<LineEndingChange> {
        Some(LineEndingChange { only, direction })
    }

    #[test]
    fn hunks_with_only_new_line_endings_name_the_direction() {
        assert_eq!(
            change(&["-a", "-b", "+a\r", "+b\r"]),
            expect(true, LineEndingDirection::ToCrlf)
        );
        assert_eq!(
            change(&["-a\r", "+a", " b", "-c\r", "+c"]),
            expect(true, LineEndingDirection::ToLf)
        );
        assert_eq!(
            change(&["-a\r", "+a", " b", "-c", "+c\r"]),
            expect(true, LineEndingDirection::Both)
        );
    }

    #[test]
    fn edits_next_to_new_line_endings_are_told_apart() {
        assert_eq!(
            change(&["-a", "-b", "-c", "+a\r", "+new\r", "+edited\r", "+c\r"]),
            expect(false, LineEndingDirection::ToCrlf)
        );
        assert_eq!(
            change(&["-a", "+a\r", " b", "+c\r"]),
            expect(false, LineEndingDirection::ToCrlf)
        );
    }

    #[test]
    fn other_changes_are_not_about_line_endings() {
        assert_eq!(change(&["-a", "+b"]), None);
        assert_eq!(change(&["-a\r", "+b\r"]), None);
        assert_eq!(change(&["-a\r", "+b"]), None);
        assert_eq!(change(&["+a\r"]), None);
        assert_eq!(
            change(&["-a", "\\ No newline at end of file", "+a\r"]),
            None
        );
    }

    #[test]
    fn the_text_says_which_way_the_endings_changed() {
        let text = |only, direction| LineEndingChange { only, direction }.text();
        assert_eq!(
            text(true, LineEndingDirection::ToCrlf),
            "Only the line endings differ: LF (Unix) is now CRLF (Windows)"
        );
        assert_eq!(
            text(false, LineEndingDirection::ToLf),
            "Line endings changed too: CRLF (Windows) is now LF (Unix)"
        );
    }
}
