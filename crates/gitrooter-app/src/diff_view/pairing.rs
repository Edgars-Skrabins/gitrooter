use std::ops::Range;

use gitrooter_git::{DiffLine, DiffLineKind, Hunk};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HunkBlock {
    Context(usize),
    Change {
        removed: Range<usize>,
        added: Range<usize>,
    },
}

pub(crate) fn hunk_blocks(hunk: &Hunk) -> Vec<HunkBlock> {
    let lines = &hunk.lines;
    let mut blocks = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        match lines[index].kind {
            DiffLineKind::Context | DiffLineKind::NoNewline => {
                blocks.push(HunkBlock::Context(index));
                index += 1;
            }
            DiffLineKind::Removed | DiffLineKind::Added => {
                let removed_start = index;
                index = run_end(lines, index, DiffLineKind::Removed);
                let added_start = index;
                index = run_end(lines, index, DiffLineKind::Added);
                blocks.push(HunkBlock::Change {
                    removed: removed_start..added_start,
                    added: added_start..index,
                });
            }
        }
    }
    blocks
}

pub(crate) fn change_rows(
    removed: Range<usize>,
    added: Range<usize>,
) -> impl Iterator<Item = (Option<usize>, Option<usize>)> {
    let count = removed.len().max(added.len());
    (0..count).map(move |offset| {
        let left = removed.start + offset;
        let right = added.start + offset;
        (
            (left < removed.end).then_some(left),
            (right < added.end).then_some(right),
        )
    })
}

fn run_end(lines: &[DiffLine], mut index: usize, kind: DiffLineKind) -> usize {
    while index < lines.len() && lines[index].kind == kind {
        index += 1;
        if lines
            .get(index)
            .is_some_and(|line| line.kind == DiffLineKind::NoNewline)
        {
            index += 1;
        }
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_view::fixtures::hunk;

    #[test]
    fn groups_removed_and_added_runs() {
        let hunk = hunk(1, 1, &[" a", "-b", "-c", "+B", " d", "+e", " f"]);
        assert_eq!(
            hunk_blocks(&hunk),
            vec![
                HunkBlock::Context(0),
                HunkBlock::Change {
                    removed: 1..3,
                    added: 3..4
                },
                HunkBlock::Context(4),
                HunkBlock::Change {
                    removed: 5..5,
                    added: 5..6
                },
                HunkBlock::Context(6),
            ]
        );
    }

    #[test]
    fn keeps_no_newline_markers_with_their_run() {
        let hunk = hunk(
            1,
            1,
            &[
                "-a",
                "\\ No newline at end of file",
                "+b",
                "\\ No newline at end of file",
            ],
        );
        assert_eq!(
            hunk_blocks(&hunk),
            vec![HunkBlock::Change {
                removed: 0..2,
                added: 2..4
            }]
        );
    }

    #[test]
    fn splits_added_then_removed_into_two_changes() {
        let hunk = hunk(1, 1, &["+a", "-b"]);
        assert_eq!(
            hunk_blocks(&hunk),
            vec![
                HunkBlock::Change {
                    removed: 0..0,
                    added: 0..1
                },
                HunkBlock::Change {
                    removed: 1..2,
                    added: 2..2
                },
            ]
        );
    }

    #[test]
    fn pairs_rows_with_fillers() {
        let rows: Vec<_> = change_rows(1..4, 4..5).collect();
        assert_eq!(
            rows,
            vec![(Some(1), Some(4)), (Some(2), None), (Some(3), None)]
        );
        let rows: Vec<_> = change_rows(2..2, 2..4).collect();
        assert_eq!(rows, vec![(None, Some(2)), (None, Some(3))]);
    }
}
