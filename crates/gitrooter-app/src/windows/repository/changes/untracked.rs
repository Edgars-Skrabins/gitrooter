use gitrooter_git::{ChangeKind, Diff, DiffLine, DiffLineKind, FileDiff, Hunk};

const MAX_BYTES: usize = 5 * 1024 * 1024;
const MAX_LINES: usize = 20_000;
const BINARY_PROBE: usize = 8000;
const NO_NEWLINE: &str = "No newline at end of file";

pub fn untracked_diff(path: &str, contents: &[u8]) -> Diff {
    let mut file = FileDiff {
        old_path: None,
        new_path: Some(path.to_owned()),
        status: ChangeKind::Added,
        old_mode: None,
        new_mode: None,
        is_binary: false,
        truncated: false,
        ignores_whitespace: false,
        additions: 0,
        deletions: 0,
        hunks: Vec::new(),
    };
    if contents[..contents.len().min(BINARY_PROBE)].contains(&0) {
        file.is_binary = true;
        return Diff { files: vec![file] };
    }
    if contents.is_empty() {
        return Diff { files: vec![file] };
    }
    let body = contents.strip_suffix(b"\n").unwrap_or(contents);
    let line_count = body.split(|byte| *byte == b'\n').count();
    if contents.len() > MAX_BYTES || line_count > MAX_LINES {
        file.truncated = true;
        file.additions = line_count;
        return Diff { files: vec![file] };
    }
    let mut lines: Vec<DiffLine> = body
        .split(|byte| *byte == b'\n')
        .enumerate()
        .map(|(index, raw)| DiffLine {
            kind: DiffLineKind::Added,
            old_line: None,
            new_line: Some(index + 1),
            text: String::from_utf8_lossy(raw.strip_suffix(b"\r").unwrap_or(raw)).into_owned(),
            raw: raw.to_vec(),
        })
        .collect();
    if !contents.ends_with(b"\n") {
        lines.push(DiffLine {
            kind: DiffLineKind::NoNewline,
            old_line: None,
            new_line: None,
            text: NO_NEWLINE.to_owned(),
            raw: NO_NEWLINE.as_bytes().to_vec(),
        });
    }
    file.additions = line_count;
    file.hunks.push(Hunk {
        header: format!("@@ -0,0 +1,{line_count} @@"),
        old_start: 0,
        old_lines: 0,
        new_start: 1,
        new_lines: line_count,
        lines,
    });
    Diff { files: vec![file] }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(diff: &Diff) -> Vec<(DiffLineKind, &[u8])> {
        diff.files[0].hunks[0]
            .lines
            .iter()
            .map(|line| (line.kind, line.raw.as_slice()))
            .collect()
    }

    #[test]
    fn shows_every_line_as_added() {
        let diff = untracked_diff("dir/a.txt", b"one\r\ntwo\n");
        let file = &diff.files[0];
        assert_eq!(file.path(), "dir/a.txt");
        assert_eq!(file.status, ChangeKind::Added);
        assert_eq!(file.additions, 2);
        assert_eq!(file.hunks[0].header, "@@ -0,0 +1,2 @@");
        assert_eq!(
            kinds(&diff),
            vec![
                (DiffLineKind::Added, b"one\r".as_slice()),
                (DiffLineKind::Added, b"two".as_slice()),
            ]
        );
        assert_eq!(file.hunks[0].lines[0].text, "one");
        assert_eq!(file.hunks[0].lines[1].new_line, Some(2));
    }

    #[test]
    fn marks_a_missing_final_newline() {
        let diff = untracked_diff("a", b"one\ntwo");
        assert_eq!(
            kinds(&diff),
            vec![
                (DiffLineKind::Added, b"one".as_slice()),
                (DiffLineKind::Added, b"two".as_slice()),
                (DiffLineKind::NoNewline, NO_NEWLINE.as_bytes()),
            ]
        );
    }

    #[test]
    fn handles_empty_binary_and_huge_files() {
        assert!(untracked_diff("a", b"").files[0].hunks.is_empty());
        let binary = untracked_diff("a.png", b"\x89PNG\0\0");
        assert!(binary.files[0].is_binary);
        assert!(binary.files[0].hunks.is_empty());
        let huge = "x\n".repeat(MAX_LINES + 1);
        let truncated = untracked_diff("big.txt", huge.as_bytes());
        assert!(truncated.files[0].truncated);
        assert!(truncated.files[0].hunks.is_empty());
    }
}
