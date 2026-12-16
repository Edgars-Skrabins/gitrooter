use std::fmt::Write;

use gitrooter_git::{ChangeKind, DiffLineKind, FileDiff, Hunk};

use crate::diff_view::{HunkRef, LineRef, LineSelection};

const DEFAULT_MODE: &str = "100644";

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PatchError {
    #[error("no added or removed lines are selected")]
    NothingSelected,
    #[error("binary, truncated or conflicted files cannot be staged by line")]
    Unsupported,
    #[error("a diff that ignores whitespace cannot be staged by line")]
    IgnoresWhitespace,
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
        if patch.changes == 0 {
            continue;
        }
        selected += patch.changes;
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
        return Err(PatchError::NothingSelected);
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
    let mut patch = HunkPatch {
        body: Vec::new(),
        old_count: 0,
        new_count: 0,
        changes: 0,
    };
    let mut kept = false;
    for (index, line) in hunk.lines.iter().enumerate() {
        let is_selected = selected(index);
        let marker = match (line.kind, is_selected, direction) {
            (DiffLineKind::NoNewline, _, _) => {
                if kept {
                    patch.body.extend_from_slice(b"\\ ");
                    patch.body.extend_from_slice(&line.raw);
                    patch.body.push(b'\n');
                }
                continue;
            }
            (DiffLineKind::Context, _, _) => Some(b' '),
            (DiffLineKind::Added, true, _) => Some(b'+'),
            (DiffLineKind::Removed, true, _) => Some(b'-'),
            (DiffLineKind::Added, false, PatchDirection::Forward)
            | (DiffLineKind::Removed, false, PatchDirection::Reverse) => None,
            (DiffLineKind::Added, false, PatchDirection::Reverse)
            | (DiffLineKind::Removed, false, PatchDirection::Forward) => Some(b' '),
        };
        kept = marker.is_some();
        let Some(marker) = marker else {
            continue;
        };
        match marker {
            b'+' => {
                patch.new_count += 1;
                patch.changes += 1;
            }
            b'-' => {
                patch.old_count += 1;
                patch.changes += 1;
            }
            _ => {
                patch.old_count += 1;
                patch.new_count += 1;
            }
        }
        patch.body.push(marker);
        patch.body.extend_from_slice(&line.raw);
        patch.body.push(b'\n');
    }
    patch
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
