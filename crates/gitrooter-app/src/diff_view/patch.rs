use std::fmt::Write;

use gitrooter_git::{ChangeKind, DiffLineKind, FileDiff, Hunk};

use crate::diff_view::{HunkRef, LineRef, LineSelection};

const DEFAULT_MODE: &str = "100644";
const NO_NEWLINE_MARKER: &[u8] = b"\\ No newline at end of file\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PatchError {
    #[error("no added or removed lines are selected")]
    NothingSelected,
    #[error("binary, truncated or conflicted files cannot be staged by line")]
    Unsupported,
    #[error("a diff that ignores whitespace cannot be staged by line")]
    IgnoresWhitespace,
    #[error("the final newline can only be removed together with the lines after it")]
    FinalNewlineOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchDirection {
    Forward,
    Reverse,
}

struct HunkPatch {
    body: Vec<u8>,
    old_count: usize,
    new_count: usize,
    changes: usize,
    selected: usize,
}

#[derive(Clone, Copy)]
struct HunkLine<'a> {
    kind: DiffLineKind,
    raw: &'a [u8],
    no_newline: bool,
    selected: bool,
}

enum HunkEntry<'a> {
    Line(HunkLine<'a>),
    FinalNewline {
        removed: HunkLine<'a>,
        added: HunkLine<'a>,
    },
}

struct PatchLine {
    marker: u8,
    raw: Vec<u8>,
    no_newline: bool,
}

#[derive(Default)]
struct PatchBody {
    reversed: Vec<PatchLine>,
    following: Option<Vec<u8>>,
}

impl PatchBody {
    fn keep(&mut self, line: &HunkLine, direction: PatchDirection) {
        if line.no_newline && self.following.is_some() {
            self.replace(line, line, direction);
            return;
        }
        self.push(b' ', line.raw, line.no_newline);
        self.following = Some(line.raw.to_vec());
    }

    fn drop_line(&mut self, line: &HunkLine, direction: PatchDirection) {
        self.push(base_marker(direction), line.raw, line.no_newline);
    }

    fn insert(&mut self, line: &HunkLine, direction: PatchDirection) {
        let raw = self.terminated(line);
        self.push(
            result_marker(direction),
            &raw,
            line.no_newline && self.following.is_none(),
        );
        self.following = Some(raw);
    }

    fn replace(&mut self, base: &HunkLine, result: &HunkLine, direction: PatchDirection) {
        match direction {
            PatchDirection::Forward => {
                self.insert(result, direction);
                self.drop_line(base, direction);
            }
            PatchDirection::Reverse => {
                self.drop_line(base, direction);
                self.insert(result, direction);
            }
        }
    }

    fn terminated(&self, line: &HunkLine) -> Vec<u8> {
        let mut raw = line.raw.to_vec();
        let follows_crlf = self
            .following
            .as_ref()
            .is_some_and(|following| following.ends_with(b"\r"));
        if line.no_newline && follows_crlf && !raw.ends_with(b"\r") {
            raw.push(b'\r');
        }
        raw
    }

    fn push(&mut self, marker: u8, raw: &[u8], no_newline: bool) {
        self.reversed.push(PatchLine {
            marker,
            raw: raw.to_vec(),
            no_newline,
        });
    }

    fn finish(self, selected: usize) -> HunkPatch {
        let mut patch = HunkPatch {
            body: Vec::new(),
            old_count: 0,
            new_count: 0,
            changes: 0,
            selected,
        };
        for line in self.reversed.iter().rev() {
            patch.old_count += usize::from(line.marker != b'+');
            patch.new_count += usize::from(line.marker != b'-');
            patch.changes += usize::from(line.marker != b' ');
            patch.body.push(line.marker);
            patch.body.extend_from_slice(&line.raw);
            patch.body.push(b'\n');
            if line.no_newline {
                patch.body.extend_from_slice(NO_NEWLINE_MARKER);
            }
        }
        patch
    }
}

fn base_marker(direction: PatchDirection) -> u8 {
    match direction {
        PatchDirection::Forward => b'-',
        PatchDirection::Reverse => b'+',
    }
}

fn result_marker(direction: PatchDirection) -> u8 {
    match direction {
        PatchDirection::Forward => b'+',
        PatchDirection::Reverse => b'-',
    }
}

pub fn hunk_patch(
    file: &FileDiff,
    hunk_ref: HunkRef,
    direction: PatchDirection,
) -> Result<Vec<u8>, PatchError> {
    let hunk = file
        .hunks
        .get(hunk_ref.hunk)
        .ok_or(PatchError::NothingSelected)?;
    build_patch(file, &LineSelection::whole_hunk(hunk_ref, hunk), direction)
}

pub fn build_patch(
    file: &FileDiff,
    selection: &LineSelection,
    direction: PatchDirection,
) -> Result<Vec<u8>, PatchError> {
    if file.ignores_whitespace {
        return Err(PatchError::IgnoresWhitespace);
    }
    if file.is_binary || file.truncated || file.status == ChangeKind::Unmerged {
        return Err(PatchError::Unsupported);
    }
    let mut body = Vec::new();
    let mut delta = 0isize;
    let mut selected = 0;
    let mut total = 0;
    for (index, hunk) in file.hunks.iter().enumerate() {
        total += hunk
            .lines
            .iter()
            .filter(|line| matches!(line.kind, DiffLineKind::Added | DiffLineKind::Removed))
            .count();
        let patch = hunk_body(hunk, direction, |line| {
            selection.contains(LineRef {
                file: selection.file(),
                hunk: index,
                line,
            })
        });
        selected += patch.selected;
        if patch.changes == 0 {
            continue;
        }
        let (old_first, new_first) = match direction {
            PatchDirection::Forward => {
                let old_first = first_line(hunk.old_start, hunk.old_lines);
                (old_first, old_first.saturating_add_signed(delta))
            }
            PatchDirection::Reverse => {
                let new_first = first_line(hunk.new_start, hunk.new_lines);
                (new_first.saturating_add_signed(-delta), new_first)
            }
        };
        delta += patch.new_count as isize - patch.old_count as isize;
        let header = format!(
            "@@ -{} +{} @@{}\n",
            range(old_first, patch.old_count),
            range(new_first, patch.new_count),
            section(&hunk.header)
        );
        body.extend_from_slice(header.as_bytes());
        body.extend_from_slice(&patch.body);
    }
    if body.is_empty() {
        return Err(if selected == 0 {
            PatchError::NothingSelected
        } else {
            PatchError::FinalNewlineOnly
        });
    }
    let mut patch = file_header(file, selected == total).into_bytes();
    patch.extend_from_slice(&body);
    Ok(patch)
}

fn hunk_body(
    hunk: &Hunk,
    direction: PatchDirection,
    selected: impl Fn(usize) -> bool,
) -> HunkPatch {
    let lines = hunk_lines(hunk, selected);
    let mut body = PatchBody::default();
    for entry in hunk_entries(&lines).iter().rev() {
        match entry {
            HunkEntry::Line(line) => {
                let in_base = match direction {
                    PatchDirection::Forward => line.kind == DiffLineKind::Removed,
                    PatchDirection::Reverse => line.kind == DiffLineKind::Added,
                };
                if line.kind == DiffLineKind::Context || (in_base && !line.selected) {
                    body.keep(line, direction);
                } else if in_base {
                    body.drop_line(line, direction);
                } else if line.selected {
                    body.insert(line, direction);
                }
            }
            HunkEntry::FinalNewline { removed, added } => {
                let (base, result) = match direction {
                    PatchDirection::Forward => (removed, added),
                    PatchDirection::Reverse => (added, removed),
                };
                let changes = if body.following.is_some() {
                    base.no_newline
                } else {
                    removed.selected || added.selected
                };
                if changes {
                    body.replace(base, result, direction);
                } else {
                    body.keep(base, direction);
                }
            }
        }
    }
    let chosen = lines
        .iter()
        .filter(|line| line.selected && line.kind != DiffLineKind::Context)
        .count();
    body.finish(chosen)
}

fn hunk_lines(hunk: &Hunk, selected: impl Fn(usize) -> bool) -> Vec<HunkLine<'_>> {
    let mut lines: Vec<HunkLine> = Vec::with_capacity(hunk.lines.len());
    for (index, line) in hunk.lines.iter().enumerate() {
        if line.kind == DiffLineKind::NoNewline {
            if let Some(last) = lines.last_mut() {
                last.no_newline = true;
            }
            continue;
        }
        lines.push(HunkLine {
            kind: line.kind,
            raw: &line.raw,
            no_newline: false,
            selected: selected(index),
        });
    }
    lines
}

fn hunk_entries<'a>(lines: &[HunkLine<'a>]) -> Vec<HunkEntry<'a>> {
    let mut entries = Vec::with_capacity(lines.len());
    for block in lines.chunk_by(|left, right| {
        (left.kind == DiffLineKind::Context) == (right.kind == DiffLineKind::Context)
    }) {
        let removed = lines_of(block, DiffLineKind::Removed);
        let added = lines_of(block, DiffLineKind::Added);
        match final_newline_change(&removed, &added) {
            Some((old, new)) => {
                entries.extend(removed[..old].iter().copied().map(HunkEntry::Line));
                entries.extend(added[..new].iter().copied().map(HunkEntry::Line));
                entries.push(HunkEntry::FinalNewline {
                    removed: removed[old],
                    added: added[new],
                });
                entries.extend(removed[old + 1..].iter().copied().map(HunkEntry::Line));
                entries.extend(added[new + 1..].iter().copied().map(HunkEntry::Line));
            }
            None => entries.extend(block.iter().copied().map(HunkEntry::Line)),
        }
    }
    entries
}

fn lines_of<'a>(block: &[HunkLine<'a>], kind: DiffLineKind) -> Vec<HunkLine<'a>> {
    block
        .iter()
        .filter(|line| line.kind == kind)
        .copied()
        .collect()
}

fn final_newline_change(removed: &[HunkLine], added: &[HunkLine]) -> Option<(usize, usize)> {
    let (last_removed, last_added) = (removed.last()?, added.last()?);
    let matching = |unterminated: &HunkLine, lines: &[HunkLine]| {
        unterminated
            .no_newline
            .then(|| {
                lines.iter().position(|line| {
                    !line.no_newline
                        && (line.raw == unterminated.raw
                            || line.raw.strip_suffix(b"\r") == Some(unterminated.raw))
                })
            })
            .flatten()
    };
    matching(last_removed, added)
        .map(|new| (removed.len() - 1, new))
        .or_else(|| matching(last_added, removed).map(|old| (old, added.len() - 1)))
}

fn file_header(file: &FileDiff, whole: bool) -> String {
    let path = file.path();
    let creates = whole && file.status == ChangeKind::Added;
    let deletes = whole && file.status == ChangeKind::Deleted;
    let old_name = quote(&format!("a/{path}"));
    let new_name = quote(&format!("b/{path}"));
    let mut header = format!("diff --git {old_name} {new_name}\n");
    let old_mode = file.old_mode.as_deref().unwrap_or(DEFAULT_MODE);
    let new_mode = file.new_mode.as_deref().unwrap_or(DEFAULT_MODE);
    if creates {
        let _ = writeln!(header, "new file mode {new_mode}");
    } else if deletes {
        let _ = writeln!(header, "deleted file mode {old_mode}");
    } else if whole && old_mode != new_mode {
        let _ = writeln!(header, "old mode {old_mode}");
        let _ = writeln!(header, "new mode {new_mode}");
    }
    let _ = writeln!(
        header,
        "--- {}",
        if creates { "/dev/null" } else { &old_name }
    );
    let _ = writeln!(
        header,
        "+++ {}",
        if deletes { "/dev/null" } else { &new_name }
    );
    header
}

fn first_line(start: usize, count: usize) -> usize {
    if count == 0 { start + 1 } else { start }
}

fn range(first: usize, count: usize) -> String {
    let start = if count == 0 {
        first.saturating_sub(1)
    } else {
        first
    };
    format!("{start},{count}")
}

fn section(header: &str) -> &str {
    header
        .strip_prefix("@@")
        .and_then(|rest| rest.find("@@").map(|end| &rest[end + 2..]))
        .unwrap_or_default()
}

fn quote(name: &str) -> String {
    if !name
        .chars()
        .any(|character| character == '"' || character == '\\' || character.is_control())
    {
        return name.to_owned();
    }
    let mut quoted = String::from("\"");
    for character in name.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\t' => quoted.push_str("\\t"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            character if character.is_ascii_control() => {
                let _ = write!(quoted, "\\{:03o}", character as u32);
            }
            character => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_view::fixtures::{file, hunk};

    fn build_text(
        file: &FileDiff,
        selection: &LineSelection,
        direction: PatchDirection,
    ) -> Result<String, PatchError> {
        build_patch(file, selection, direction).map(|patch| String::from_utf8(patch).unwrap())
    }

    fn hunk_text(
        file: &FileDiff,
        hunk_ref: HunkRef,
        direction: PatchDirection,
    ) -> Result<String, PatchError> {
        hunk_patch(file, hunk_ref, direction).map(|patch| String::from_utf8(patch).unwrap())
    }

    fn select(file_index: usize, lines: &[(usize, usize)]) -> LineSelection {
        let mut selection = LineSelection::new(file_index);
        for (hunk, line) in lines {
            selection.insert(LineRef {
                file: file_index,
                hunk: *hunk,
                line: *line,
            });
        }
        selection
    }

    fn two_hunks() -> FileDiff {
        file(
            "a.txt",
            ChangeKind::Modified,
            vec![
                hunk(1, 1, &[" one", "-two", "+TWO", "+extra", " three"]),
                hunk(10, 11, &[" ten", "-eleven", "+ELEVEN", " twelve"]),
            ],
        )
    }

    #[test]
    fn stages_a_single_added_and_removed_pair() {
        let patch = build_text(
            &two_hunks(),
            &select(0, &[(0, 1), (0, 2)]),
            PatchDirection::Forward,
        )
        .unwrap();
        assert_eq!(
            patch,
            "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n"
        );
    }

    #[test]
    fn turns_unselected_removed_lines_into_context_when_staging() {
        let patch =
            build_text(&two_hunks(), &select(0, &[(0, 3)]), PatchDirection::Forward).unwrap();
        assert!(patch.ends_with("@@ -1,3 +1,4 @@\n one\n two\n+extra\n three\n"));
    }

    #[test]
    fn turns_unselected_added_lines_into_context_when_reversing() {
        let patch =
            build_text(&two_hunks(), &select(0, &[(0, 1)]), PatchDirection::Reverse).unwrap();
        assert!(patch.ends_with("@@ -1,5 +1,4 @@\n one\n-two\n TWO\n extra\n three\n"));
    }

    #[test]
    fn shifts_later_hunks_by_earlier_selected_changes() {
        let selection = select(0, &[(0, 3), (1, 1), (1, 2)]);
        let forward = build_text(&two_hunks(), &selection, PatchDirection::Forward).unwrap();
        assert!(forward.contains("@@ -1,3 +1,4 @@\n"));
        assert!(forward.contains("@@ -10,3 +11,3 @@\n ten\n-eleven\n+ELEVEN\n twelve\n"));
        let forward_second_only = build_text(
            &two_hunks(),
            &select(0, &[(1, 1), (1, 2)]),
            PatchDirection::Forward,
        )
        .unwrap();
        assert!(forward_second_only.contains("@@ -10,3 +10,3 @@\n"));
        let reverse = build_text(&two_hunks(), &selection, PatchDirection::Reverse).unwrap();
        assert!(reverse.contains("@@ -1,3 +1,4 @@\n one\n TWO\n+extra\n three\n"));
        assert!(reverse.contains("@@ -10,3 +11,3 @@\n"));
        let reverse_second_only = build_text(
            &two_hunks(),
            &select(0, &[(1, 1), (1, 2)]),
            PatchDirection::Reverse,
        )
        .unwrap();
        assert!(reverse_second_only.contains("@@ -11,3 +11,3 @@\n"));
    }

    #[test]
    fn ignores_context_only_selections() {
        assert!(
            build_text(
                &two_hunks(),
                &select(0, &[(0, 0), (1, 3)]),
                PatchDirection::Forward
            ) == Err(PatchError::NothingSelected)
        );
        assert!(
            build_text(
                &two_hunks(),
                &LineSelection::new(0),
                PatchDirection::Reverse
            ) == Err(PatchError::NothingSelected)
        );
    }

    #[test]
    fn builds_whole_hunk_patches() {
        let file = two_hunks();
        let patch =
            hunk_text(&file, HunkRef { file: 0, hunk: 1 }, PatchDirection::Forward).unwrap();
        assert_eq!(
            patch,
            "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -10,3 +10,3 @@\n ten\n-eleven\n+ELEVEN\n twelve\n"
        );
        assert!(hunk_text(&file, HunkRef { file: 0, hunk: 5 }, PatchDirection::Forward).is_err());
    }

    #[test]
    fn keeps_hunk_section_text() {
        let mut file = two_hunks();
        file.hunks[1].header = "@@ -10,3 +11,3 @@ fn main() {".to_owned();
        let patch =
            hunk_text(&file, HunkRef { file: 0, hunk: 1 }, PatchDirection::Forward).unwrap();
        assert!(patch.contains("@@ -10,3 +10,3 @@ fn main() {\n"));
    }

    #[test]
    fn creates_and_deletes_whole_files() {
        let added = file(
            "new.txt",
            ChangeKind::Added,
            vec![hunk(0, 1, &["+a", "+b"])],
        );
        let whole = build_text(
            &added,
            &select(0, &[(0, 0), (0, 1)]),
            PatchDirection::Reverse,
        )
        .unwrap();
        assert_eq!(
            whole,
            "diff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+a\n+b\n"
        );
        let partial = build_text(&added, &select(0, &[(0, 1)]), PatchDirection::Reverse).unwrap();
        assert_eq!(
            partial,
            "diff --git a/new.txt b/new.txt\n--- a/new.txt\n+++ b/new.txt\n@@ -1,1 +1,2 @@\n a\n+b\n"
        );
        let deleted = file(
            "old.txt",
            ChangeKind::Deleted,
            vec![hunk(1, 0, &["-a", "-b"])],
        );
        let whole = build_text(
            &deleted,
            &select(0, &[(0, 0), (0, 1)]),
            PatchDirection::Forward,
        )
        .unwrap();
        assert_eq!(
            whole,
            "diff --git a/old.txt b/old.txt\ndeleted file mode 100644\n--- a/old.txt\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-a\n-b\n"
        );
        let partial = build_text(&deleted, &select(0, &[(0, 0)]), PatchDirection::Forward).unwrap();
        assert_eq!(
            partial,
            "diff --git a/old.txt b/old.txt\n--- a/old.txt\n+++ b/old.txt\n@@ -1,2 +1,1 @@\n-a\n b\n"
        );
    }

    #[test]
    fn keeps_file_modes() {
        let mut added = file("run.sh", ChangeKind::Added, vec![hunk(0, 1, &["+a"])]);
        added.new_mode = Some("100755".to_owned());
        let whole = build_text(&added, &select(0, &[(0, 0)]), PatchDirection::Reverse).unwrap();
        assert!(whole.contains("new file mode 100755\n"));
        let mut changed = two_hunks();
        changed.old_mode = Some("100644".to_owned());
        changed.new_mode = Some("100755".to_owned());
        let all = select(0, &[(0, 1), (0, 2), (0, 3), (1, 1), (1, 2)]);
        let whole = build_text(&changed, &all, PatchDirection::Forward).unwrap();
        assert!(whole.contains("old mode 100644\nnew mode 100755\n"));
        let partial = build_text(&changed, &select(0, &[(0, 3)]), PatchDirection::Forward).unwrap();
        assert!(!partial.contains("mode"));
    }

    #[test]
    fn keeps_no_newline_markers_of_kept_lines() {
        let file = file(
            "a.txt",
            ChangeKind::Modified,
            vec![hunk(
                1,
                1,
                &[
                    " a",
                    "-b",
                    "\\ No newline at end of file",
                    "+c",
                    "\\ No newline at end of file",
                ],
            )],
        );
        let both = build_text(
            &file,
            &select(0, &[(0, 1), (0, 3)]),
            PatchDirection::Forward,
        )
        .unwrap();
        assert!(both.ends_with(
            "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+c\n\\ No newline at end of file\n"
        ));
        let removed_only =
            build_text(&file, &select(0, &[(0, 1)]), PatchDirection::Forward).unwrap();
        assert!(removed_only.ends_with("@@ -1,2 +1,1 @@\n a\n-b\n\\ No newline at end of file\n"));
    }

    #[test]
    fn refuses_to_remove_the_final_newline_before_kept_lines() {
        let file = file(
            "a.txt",
            ChangeKind::Modified,
            vec![hunk(
                1,
                1,
                &["-a", "-b", "+a", "\\ No newline at end of file"],
            )],
        );
        let newline_only = build_text(&file, &select(0, &[(0, 2)]), PatchDirection::Forward);
        assert_eq!(newline_only, Err(PatchError::FinalNewlineOnly));
        let with_removal = build_text(
            &file,
            &select(0, &[(0, 1), (0, 2)]),
            PatchDirection::Forward,
        )
        .unwrap();
        assert!(
            with_removal.ends_with("@@ -1,2 +1,1 @@\n-a\n+a\n\\ No newline at end of file\n-b\n")
        );
    }

    #[test]
    fn refuses_binary_truncated_and_unmerged_files() {
        let mut file = two_hunks();
        let selection = select(0, &[(0, 1)]);
        file.is_binary = true;
        assert_eq!(
            build_text(&file, &selection, PatchDirection::Forward),
            Err(PatchError::Unsupported)
        );
        file.is_binary = false;
        file.status = ChangeKind::Unmerged;
        assert_eq!(
            build_text(&file, &selection, PatchDirection::Forward),
            Err(PatchError::Unsupported)
        );
    }

    #[test]
    fn refuses_whitespace_insensitive_diffs() {
        let mut file = two_hunks();
        file.ignores_whitespace = true;
        assert_eq!(
            build_text(&file, &select(0, &[(0, 1)]), PatchDirection::Forward),
            Err(PatchError::IgnoresWhitespace)
        );
    }

    #[test]
    fn quotes_unusual_paths() {
        assert_eq!(quote("a/plain name.txt"), "a/plain name.txt");
        assert_eq!(quote("a/café.txt"), "a/café.txt");
        assert_eq!(quote("a/tab\there"), "\"a/tab\\there\"");
        assert_eq!(quote("a/q\"uote\\"), "\"a/q\\\"uote\\\\\"");
        assert_eq!(quote("a/bell\u{7}"), "\"a/bell\\007\"");
    }
}
