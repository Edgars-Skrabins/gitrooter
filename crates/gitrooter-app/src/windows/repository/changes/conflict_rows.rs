use std::ops::Range;

use gitrooter_git::{ConflictBlock, ConflictPart};
use slint::{ModelRc, VecModel};

use crate::diff_view::{HighlightSpan, display_line, inline_changes, line_columns, view_syntax};
use crate::model_index::count;
use crate::windows::repository::changes::conflict_draft::{Draft, Resolution};
use crate::{ConflictCell, ConflictRow, ConflictRowKind};

const CONTEXT_LINES: usize = 3;
const FEWEST_FOLDED: usize = 4;

#[derive(Debug, Clone, Default)]
pub struct Colours {
    pub ours: Vec<Vec<HighlightSpan>>,
    pub theirs: Vec<Vec<HighlightSpan>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub stacked: bool,
    pub original: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub rows: Vec<ConflictRow>,
    pub columns: usize,
}

struct Builder<'a> {
    draft: &'a Draft,
    colours: &'a Colours,
    look: Look,
    page: Page,
    ours: usize,
    theirs: usize,
}

pub fn conflict_page(draft: &Draft, colours: &Colours, look: Look) -> Page {
    let mut builder = Builder {
        draft,
        colours,
        look,
        page: Page {
            rows: Vec::new(),
            columns: 0,
        },
        ours: 0,
        theirs: 0,
    };
    let last = draft.file.parts.len().saturating_sub(1);
    let mut conflict = 0;
    for (index, part) in draft.file.parts.iter().enumerate() {
        match part {
            ConflictPart::Text(text) => builder.text(index, text, index == 0, index == last),
            ConflictPart::Conflict(block) => {
                builder.conflict(conflict, block);
                conflict += 1;
            }
        }
    }
    builder.page
}

pub fn lines(contents: &[u8]) -> Vec<String> {
    contents
        .split_inclusive(|byte| *byte == b'\n')
        .map(|line| {
            let line = line.strip_suffix(b"\n").unwrap_or(line);
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            String::from_utf8_lossy(line).into_owned()
        })
        .collect()
}

type Changes = Vec<Vec<Range<usize>>>;

fn changed_parts(ours: &[String], theirs: &[String]) -> (Changes, Changes) {
    if ours.len() != theirs.len() {
        return (vec![Vec::new(); ours.len()], vec![Vec::new(); theirs.len()]);
    }
    ours.iter()
        .zip(theirs)
        .map(|(ours, theirs)| inline_changes(ours, theirs))
        .map(|changes| (changes.old, changes.new))
        .unzip()
}

impl Builder<'_> {
    fn push(
        &mut self,
        kind: ConflictRowKind,
        conflict: usize,
        fill: impl FnOnce(&mut ConflictRow),
    ) {
        let mut row = ConflictRow {
            kind,
            conflict: count(conflict),
            ..ConflictRow::default()
        };
        row.current = !matches!(kind, ConflictRowKind::Text | ConflictRowKind::Fold)
            && self.draft.current == conflict;
        fill(&mut row);
        self.page.rows.push(row);
    }

    fn cell(
        &mut self,
        text: &str,
        number: usize,
        spans: Option<&Vec<HighlightSpan>>,
        changes: &[Range<usize>],
    ) -> ConflictCell {
        self.page.columns = self.page.columns.max(line_columns(text));
        let spans = spans.map_or(&[][..], Vec::as_slice);
        let segments = if spans.is_empty() && changes.is_empty() {
            Vec::new()
        } else {
            view_syntax(text, spans, changes)
        };
        ConflictCell {
            present: true,
            number: count(number),
            text: display_line(text).into(),
            segments: if segments.is_empty() {
                ModelRc::default()
            } else {
                ModelRc::new(VecModel::from(segments))
            },
        }
    }

    fn side_cell(
        &mut self,
        text: &str,
        position: usize,
        theirs: bool,
        changes: &[Range<usize>],
    ) -> ConflictCell {
        let colours = self.colours;
        let spans = if theirs {
            &colours.theirs
        } else {
            &colours.ours
        };
        self.cell(text, position + 1, spans.get(position), changes)
    }

    fn text(&mut self, part: usize, text: &[u8], first: bool, last: bool) {
        let lines = lines(text);
        let before = if first { 0 } else { CONTEXT_LINES };
        let after = if last { 0 } else { CONTEXT_LINES };
        let folds =
            !self.draft.unfolded.contains(&part) && lines.len() >= before + after + FEWEST_FOLDED;
        for (index, line) in lines.iter().enumerate() {
            if folds && index >= before && index + after < lines.len() {
                if index == before {
                    let hidden = lines.len() - before - after;
                    self.push(ConflictRowKind::Fold, part, |row| {
                        row.title = format!("Show {hidden} unchanged lines").into();
                    });
                }
                continue;
            }
            let cell = self.side_cell(line, self.ours + index, false, &[]);
            self.push(ConflictRowKind::Text, part, |row| row.left = cell);
        }
        self.ours += lines.len();
        self.theirs += lines.len();
    }

    fn conflict(&mut self, index: usize, conflict: &ConflictBlock) {
        let ours = lines(&conflict.ours);
        let theirs = lines(&conflict.theirs);
        let draft = self.draft;
        let editing = draft.editing.get(&index);
        let resolution = draft.resolutions[index]
            .as_ref()
            .filter(|_| editing.is_none());
        let total = draft.resolutions.len();
        self.push(ConflictRowKind::Header, index, |row| {
            row.title = format!("Conflict {} of {total}", index + 1).into();
            row.detail = resolution.map(Resolution::title).unwrap_or_default().into();
            row.resolved = resolution.is_some();
            row.editing = editing.is_some();
            row.can_edit = draft.can_edit(index);
        });
        match resolution {
            Some(resolution) => self.result(index, conflict, resolution, &ours, &theirs),
            None => {
                self.sides(index, &ours, &theirs);
                if self.look.original {
                    self.original(index, conflict);
                }
                if let Some(text) = editing {
                    self.push(ConflictRowKind::Editor, index, |row| {
                        row.text = text.as_str().into();
                        row.lines = count(text.lines().count());
                    });
                }
            }
        }
        self.push(ConflictRowKind::End, index, |_| {});
        self.ours += ours.len();
        self.theirs += theirs.len();
    }

    fn sides(&mut self, index: usize, ours: &[String], theirs: &[String]) {
        let (ours_changes, theirs_changes) = changed_parts(ours, theirs);
        if self.look.stacked {
            for (theirs_side, side, changes) in [
                (false, ours, &ours_changes),
                (true, theirs, &theirs_changes),
            ] {
                self.push(ConflictRowKind::Names, index, |row| {
                    row.stacked = true;
                    row.theirs = theirs_side;
                    row.empty = side.is_empty();
                });
                let start = if theirs_side { self.theirs } else { self.ours };
                for (position, line) in side.iter().enumerate() {
                    let cell =
                        self.side_cell(line, start + position, theirs_side, &changes[position]);
                    self.push(ConflictRowKind::Sides, index, |row| {
                        row.stacked = true;
                        row.theirs = theirs_side;
                        row.left = cell;
                    });
                }
            }
            return;
        }
        self.push(ConflictRowKind::Names, index, |_| {});
        for position in 0..ours.len().max(theirs.len()).max(1) {
            let left = ours.get(position).map(|line| {
                self.side_cell(line, self.ours + position, false, &ours_changes[position])
            });
            let right = theirs.get(position).map(|line| {
                self.side_cell(
                    line,
                    self.theirs + position,
                    true,
                    &theirs_changes[position],
                )
            });
            self.push(ConflictRowKind::Sides, index, |row| {
                row.left = left.unwrap_or_default();
                row.right = right.unwrap_or_default();
            });
        }
    }

    fn original(&mut self, index: usize, conflict: &ConflictBlock) {
        let title = match &conflict.original {
            None => "The original lines are not known",
            Some(original) if original.is_empty() => "Originally there was nothing here",
            Some(_) => "Original",
        };
        self.push(ConflictRowKind::OriginalName, index, |row| {
            row.title = title.into();
        });
        for line in lines(conflict.original.as_deref().unwrap_or_default()) {
            let cell = self.cell(&line, 0, None, &[]);
            self.push(ConflictRowKind::Original, index, |row| row.left = cell);
        }
    }

    fn result(
        &mut self,
        index: usize,
        conflict: &ConflictBlock,
        resolution: &Resolution,
        ours: &[String],
        theirs: &[String],
    ) {
        let mut cells = Vec::new();
        if matches!(resolution, Resolution::Ours | Resolution::Both) {
            for (position, line) in ours.iter().enumerate() {
                cells.push(self.side_cell(line, self.ours + position, false, &[]));
            }
        }
        if matches!(resolution, Resolution::Theirs | Resolution::Both) {
            for (position, line) in theirs.iter().enumerate() {
                cells.push(self.side_cell(line, self.theirs + position, true, &[]));
            }
        }
        if let Resolution::Edited(_) = resolution {
            for line in lines(&resolution.contents(conflict)) {
                cells.push(self.cell(&line, 0, None, &[]));
            }
        }
        if cells.is_empty() {
            self.push(ConflictRowKind::Nothing, index, |_| {});
        }
        for mut cell in cells {
            cell.number = 0;
            self.push(ConflictRowKind::Result, index, |row| row.left = cell);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gitrooter_git::ConflictFile;

    use super::*;

    const BESIDE: Look = Look {
        stacked: false,
        original: false,
    };

    fn draft() -> Draft {
        let before: String = (1..=10).map(|line| format!("before {line}\n")).collect();
        let text = format!(
            "{before}<<<<<<< HEAD\nours 1\nours 2\n||||||| base\nold\n=======\ntheirs\n>>>>>>> feat\nafter\n"
        );
        Draft::new(Arc::new(
            ConflictFile::parse("a.txt", text.as_bytes()).unwrap(),
        ))
    }

    fn outline(draft: &Draft, look: Look) -> Vec<String> {
        conflict_page(draft, &Colours::default(), look)
            .rows
            .iter()
            .map(|row| match row.kind {
                ConflictRowKind::Text | ConflictRowKind::Result | ConflictRowKind::Original => {
                    row.left.text.to_string()
                }
                ConflictRowKind::Fold | ConflictRowKind::OriginalName => row.title.to_string(),
                ConflictRowKind::Header => format!("{} {}", row.title, row.detail),
                ConflictRowKind::Sides => format!("{}|{}", row.left.text, row.right.text),
                ConflictRowKind::Names => "names".to_owned(),
                ConflictRowKind::Editor => format!("edit {:?}", row.text.as_str()),
                ConflictRowKind::Nothing => "nothing".to_owned(),
                ConflictRowKind::End => "end".to_owned(),
            })
            .collect()
    }

    #[test]
    fn sides_are_shown_next_to_each_other_with_folded_text() {
        assert_eq!(
            outline(&draft(), BESIDE),
            [
                "Show 7 unchanged lines",
                "before 8",
                "before 9",
                "before 10",
                "Conflict 1 of 1 ",
                "names",
                "ours 1|theirs",
                "ours 2|",
                "end",
                "after",
            ]
        );
        let mut unfolded = draft();
        unfolded.unfolded.insert(0);
        assert_eq!(outline(&unfolded, BESIDE)[0], "before 1");
    }

    #[test]
    fn narrow_windows_stack_the_sides_and_show_the_original() {
        let look = Look {
            stacked: true,
            original: true,
        };
        assert_eq!(
            outline(&draft(), look)[4..],
            [
                "Conflict 1 of 1 ",
                "names",
                "ours 1|",
                "ours 2|",
                "names",
                "theirs|",
                "Original",
                "old",
                "end",
                "after",
            ]
        );
    }

    #[test]
    fn choices_show_only_their_lines() {
        let mut draft = draft();
        draft.choose(0, Some(Resolution::Both));
        assert_eq!(
            outline(&draft, BESIDE)[4..9],
            [
                "Conflict 1 of 1 Resolved with both, ours first",
                "ours 1",
                "ours 2",
                "theirs",
                "end",
            ]
        );
        draft.choose(0, Some(Resolution::Edited(String::new())));
        assert_eq!(outline(&draft, BESIDE)[5], "nothing");
        draft.edit(0);
        assert!(outline(&draft, BESIDE).contains(&"edit \"\"".to_owned()));
    }

    #[test]
    fn differing_parts_of_paired_lines_are_marked() {
        let changes = |ours: &str, theirs: &str| {
            let (ours, theirs) = (lines(ours.as_bytes()), lines(theirs.as_bytes()));
            changed_parts(&ours, &theirs)
        };
        let (ours, theirs) = changes("count = 50\n", "count = 250\n");
        assert_eq!(ours.concat().as_slice(), std::slice::from_ref(&(8..10)));
        assert_eq!(theirs.concat().as_slice(), std::slice::from_ref(&(8..11)));
        let (ours, theirs) = changes("one\n", "one\ntwo\n");
        assert!(ours.concat().is_empty() && theirs.concat().is_empty());
    }

    #[test]
    fn line_numbers_follow_each_side() {
        let page = conflict_page(&draft(), &Colours::default(), BESIDE);
        let sides = page
            .rows
            .iter()
            .find(|row| row.kind == ConflictRowKind::Sides)
            .unwrap();
        assert_eq!((sides.left.number, sides.right.number), (11, 11));
        assert_eq!(page.rows.last().unwrap().left.number, 13);
        assert_eq!(page.columns, "before 10".len());
    }
}
