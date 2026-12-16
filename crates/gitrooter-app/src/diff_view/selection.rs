use std::collections::BTreeSet;

use gitrooter_git::Hunk;

use crate::diff_view::{HunkRef, LineRef};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LineSelection {
    file: usize,
    lines: BTreeSet<LineRef>,
}

impl LineSelection {
    pub fn new(file: usize) -> LineSelection {
        LineSelection {
            file,
            lines: BTreeSet::new(),
        }
    }

    pub fn from_lines(lines: impl IntoIterator<Item = LineRef>) -> Option<LineSelection> {
        let mut lines = lines.into_iter().peekable();
        let mut selection = LineSelection::new(lines.peek()?.file);
        for line in lines {
            selection.insert(line);
        }
        Some(selection)
    }

    pub fn whole_hunk(hunk_ref: HunkRef, hunk: &Hunk) -> LineSelection {
        LineSelection {
            file: hunk_ref.file,
            lines: (0..hunk.lines.len())
                .map(|line| LineRef {
                    file: hunk_ref.file,
                    hunk: hunk_ref.hunk,
                    line,
                })
                .collect(),
        }
    }

    pub fn file(&self) -> usize {
        self.file
    }

    pub fn lines(&self) -> impl Iterator<Item = LineRef> + '_ {
        self.lines.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn contains(&self, line: LineRef) -> bool {
        self.lines.contains(&line)
    }

    pub fn insert(&mut self, line: LineRef) -> bool {
        line.file == self.file && self.lines.insert(line)
    }

    pub fn remove(&mut self, line: LineRef) -> bool {
        self.lines.remove(&line)
    }

    pub fn toggle(&mut self, line: LineRef) -> bool {
        if self.remove(line) {
            return false;
        }
        self.insert(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_view::fixtures::hunk;

    fn line(file: usize, hunk: usize, line: usize) -> LineRef {
        LineRef { file, hunk, line }
    }

    #[test]
    fn keeps_lines_of_the_first_file_only() {
        let selection =
            LineSelection::from_lines([line(2, 0, 1), line(3, 0, 1), line(2, 1, 0)]).unwrap();
        assert_eq!(selection.file(), 2);
        assert_eq!(
            selection.lines().collect::<Vec<_>>(),
            vec![line(2, 0, 1), line(2, 1, 0)]
        );
        assert!(LineSelection::from_lines([]).is_none());
    }

    #[test]
    fn inserts_removes_and_toggles() {
        let mut selection = LineSelection::new(0);
        assert!(selection.insert(line(0, 0, 0)));
        assert!(!selection.insert(line(0, 0, 0)));
        assert!(!selection.insert(line(1, 0, 0)));
        assert!(!selection.toggle(line(0, 0, 0)));
        assert!(selection.is_empty());
        assert!(selection.toggle(line(0, 0, 4)));
        assert!(selection.contains(line(0, 0, 4)));
        assert!(selection.remove(line(0, 0, 4)));
        assert_eq!(selection.len(), 0);
    }

    #[test]
    fn selects_a_whole_hunk() {
        let hunk = hunk(1, 1, &[" a", "-b", "+c"]);
        let selection = LineSelection::whole_hunk(HunkRef { file: 4, hunk: 2 }, &hunk);
        assert_eq!(selection.file(), 4);
        assert_eq!(
            selection.lines().collect::<Vec<_>>(),
            vec![line(4, 2, 0), line(4, 2, 1), line(4, 2, 2)]
        );
    }
}
