use std::ops::Range;

use gitrooter_git::{DiffLineKind, Hunk};

use crate::diff_view::line_limit::is_long_line;
use crate::diff_view::pairing::{HunkBlock, change_rows, hunk_blocks};

const MAX_COMPARISONS: usize = 250_000;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InlineChanges {
    pub old: Vec<Range<usize>>,
    pub new: Vec<Range<usize>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Word,
    Space,
    Other,
}

pub fn inline_changes(old: &str, new: &str) -> InlineChanges {
    let old_tokens = tokenize(old);
    let new_tokens = tokenize(new);
    let same = |left: &Range<usize>, right: &Range<usize>| old[left.clone()] == new[right.clone()];
    let prefix = old_tokens
        .iter()
        .zip(&new_tokens)
        .take_while(|(left, right)| same(left, right))
        .count();
    let suffix = old_tokens[prefix..]
        .iter()
        .rev()
        .zip(new_tokens[prefix..].iter().rev())
        .take_while(|(left, right)| same(left, right))
        .count();
    let old_middle = &old_tokens[prefix..old_tokens.len() - suffix];
    let new_middle = &new_tokens[prefix..new_tokens.len() - suffix];
    let (old_changed, new_changed) =
        if old_middle.len().saturating_mul(new_middle.len()) > MAX_COMPARISONS {
            (vec![true; old_middle.len()], vec![true; new_middle.len()])
        } else {
            changed_tokens(old_middle, new_middle, same)
        };
    InlineChanges {
        old: merge_ranges(old_middle, &old_changed),
        new: merge_ranges(new_middle, &new_changed),
    }
}

pub fn hunk_inline_changes(hunk: &Hunk) -> Vec<Vec<Range<usize>>> {
    let mut changes = vec![Vec::new(); hunk.lines.len()];
    for block in hunk_blocks(hunk) {
        let HunkBlock::Change { removed, added } = block else {
            continue;
        };
        for (left, right) in change_rows(removed, added) {
            let (Some(left), Some(right)) = (left, right) else {
                continue;
            };
            let (old, new) = (&hunk.lines[left], &hunk.lines[right]);
            if old.kind != DiffLineKind::Removed
                || new.kind != DiffLineKind::Added
                || is_long_line(&old.text)
                || is_long_line(&new.text)
            {
                continue;
            }
            let pair = inline_changes(&old.text, &new.text);
            changes[left] = pair.old;
            changes[right] = pair.new;
        }
    }
    changes
}

fn tokenize(text: &str) -> Vec<Range<usize>> {
    let mut tokens = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, first)) = chars.next() {
        let class = char_class(first);
        let mut end = start + first.len_utf8();
        if class != CharClass::Other {
            while let Some(&(index, next)) = chars.peek() {
                if char_class(next) != class {
                    break;
                }
                end = index + next.len_utf8();
                chars.next();
            }
        }
        tokens.push(start..end);
    }
    tokens
}

fn char_class(character: char) -> CharClass {
    if character.is_alphanumeric() || character == '_' {
        CharClass::Word
    } else if character.is_whitespace() {
        CharClass::Space
    } else {
        CharClass::Other
    }
}

fn changed_tokens(
    old: &[Range<usize>],
    new: &[Range<usize>],
    same: impl Fn(&Range<usize>, &Range<usize>) -> bool,
) -> (Vec<bool>, Vec<bool>) {
    let width = new.len() + 1;
    let mut lengths = vec![0u32; (old.len() + 1) * width];
    for left in (0..old.len()).rev() {
        for right in (0..new.len()).rev() {
            lengths[left * width + right] = if same(&old[left], &new[right]) {
                lengths[(left + 1) * width + right + 1] + 1
            } else {
                lengths[(left + 1) * width + right].max(lengths[left * width + right + 1])
            };
        }
    }
    let mut old_changed = vec![true; old.len()];
    let mut new_changed = vec![true; new.len()];
    let (mut left, mut right) = (0, 0);
    while left < old.len() && right < new.len() {
        if same(&old[left], &new[right]) {
            old_changed[left] = false;
            new_changed[right] = false;
            left += 1;
            right += 1;
        } else if lengths[(left + 1) * width + right] >= lengths[left * width + right + 1] {
            left += 1;
        } else {
            right += 1;
        }
    }
    (old_changed, new_changed)
}

fn merge_ranges(tokens: &[Range<usize>], changed: &[bool]) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for (token, _) in tokens.iter().zip(changed).filter(|(_, changed)| **changed) {
        match ranges.last_mut() {
            Some(last) if last.end == token.start => last.end = token.end,
            _ => ranges.push(token.clone()),
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_view::fixtures::hunk;

    fn slices<'a>(text: &'a str, ranges: &[Range<usize>]) -> Vec<&'a str> {
        ranges.iter().map(|range| &text[range.clone()]).collect()
    }

    #[test]
    fn finds_nothing_in_identical_lines() {
        assert_eq!(
            inline_changes("let x = 1;", "let x = 1;"),
            InlineChanges::default()
        );
        assert_eq!(inline_changes("", ""), InlineChanges::default());
    }

    #[test]
    fn marks_a_changed_word() {
        let old = "let value = compute(a, b);";
        let new = "let value = compute(a, c);";
        let changes = inline_changes(old, new);
        assert_eq!(slices(old, &changes.old), vec!["b"]);
        assert_eq!(slices(new, &changes.new), vec!["c"]);
    }

    #[test]
    fn marks_insertions_only_on_the_new_side() {
        let old = "call(a)";
        let new = "call(a, b)";
        let changes = inline_changes(old, new);
        assert!(changes.old.is_empty());
        assert_eq!(slices(new, &changes.new), vec![", b"]);
    }

    #[test]
    fn marks_several_separate_changes() {
        let old = "one two three four";
        let new = "one TWO three FOUR";
        let changes = inline_changes(old, new);
        assert_eq!(slices(old, &changes.old), vec!["two", "four"]);
        assert_eq!(slices(new, &changes.new), vec!["TWO", "FOUR"]);
    }

    #[test]
    fn handles_empty_sides() {
        let changes = inline_changes("", "text here");
        assert!(changes.old.is_empty());
        assert_eq!(changes.new, vec![0..9]);
        let changes = inline_changes("gone", "");
        assert_eq!(changes.old, vec![0..4]);
        assert!(changes.new.is_empty());
    }

    #[test]
    fn keeps_ranges_on_char_boundaries_with_non_ascii_text() {
        let old = "naïve café → 東京 🎉 x";
        let new = "naïve cafe → 大阪 🎊 x";
        let changes = inline_changes(old, new);
        for range in &changes.old {
            assert!(old.is_char_boundary(range.start) && old.is_char_boundary(range.end));
        }
        for range in &changes.new {
            assert!(new.is_char_boundary(range.start) && new.is_char_boundary(range.end));
        }
        assert_eq!(slices(old, &changes.old), vec!["café", "東京", "🎉"]);
        assert_eq!(slices(new, &changes.new), vec!["cafe", "大阪", "🎊"]);
    }

    #[test]
    fn treats_tabs_as_whitespace_tokens() {
        let old = "\tif x {";
        let new = "\t\tif x {";
        let changes = inline_changes(old, new);
        assert_eq!(slices(old, &changes.old), vec!["\t"]);
        assert_eq!(slices(new, &changes.new), vec!["\t\t"]);
        let changes = inline_changes("a\tb", "a\tc");
        assert_eq!(changes.old, vec![2..3]);
        assert_eq!(changes.new, vec![2..3]);
    }

    #[test]
    fn falls_back_to_the_whole_middle_for_huge_lines() {
        let old: String = (0..1000).map(|index| format!("a{index} ")).collect();
        let new: String = (0..1000).map(|index| format!("b{index} ")).collect();
        let changes = inline_changes(&old, &new);
        assert_eq!(changes.old, vec![0..old.len() - 1]);
        assert_eq!(changes.new, vec![0..new.len() - 1]);
    }

    #[test]
    fn pairs_removed_and_added_lines_of_a_hunk() {
        let hunk = hunk(
            1,
            1,
            &[" same", "-old a", "-old b", "+new a", " tail", "+extra"],
        );
        let changes = hunk_inline_changes(&hunk);
        assert_eq!(changes.len(), 6);
        assert!(changes[0].is_empty());
        assert_eq!(changes[1], vec![0..3]);
        assert!(changes[2].is_empty());
        assert_eq!(changes[3], vec![0..3]);
        assert!(changes[4].is_empty());
        assert!(changes[5].is_empty());
    }

    #[test]
    fn skips_pairs_with_a_line_too_long_to_show() {
        let old = format!("-{}", "a ".repeat(2_000));
        let new = format!("+{}", "b ".repeat(2_000));
        let changes = hunk_inline_changes(&hunk(1, 1, &[old.as_str(), new.as_str()]));
        assert!(changes.iter().all(Vec::is_empty));
    }
}
