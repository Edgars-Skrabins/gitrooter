use gitrooter_git::{ChangeKind, DiffLine, DiffLineKind, FileDiff, Hunk};

pub fn hunk(old_start: usize, new_start: usize, lines: &[&str]) -> Hunk {
    let mut old_line = old_start;
    let mut new_line = new_start;
    let mut old_lines = 0;
    let mut new_lines = 0;
    let mut parsed = Vec::new();
    for line in lines {
        let (marker, text) = line.split_at(1);
        let (kind, old, new, text) = match marker {
            "+" => {
                new_lines += 1;
                new_line += 1;
                (DiffLineKind::Added, None, Some(new_line - 1), text)
            }
            "-" => {
                old_lines += 1;
                old_line += 1;
                (DiffLineKind::Removed, Some(old_line - 1), None, text)
            }
            "\\" => (
                DiffLineKind::NoNewline,
                None,
                None,
                text.strip_prefix(' ').unwrap_or(text),
            ),
            _ => {
                old_lines += 1;
                new_lines += 1;
                old_line += 1;
                new_line += 1;
                (
                    DiffLineKind::Context,
                    Some(old_line - 1),
                    Some(new_line - 1),
                    text,
                )
            }
        };
        parsed.push(DiffLine {
            kind,
            old_line: old,
            new_line: new,
            text: text.strip_suffix('\r').unwrap_or(text).to_owned(),
            raw: text.as_bytes().to_vec(),
        });
    }
    Hunk {
        header: format!("@@ -{old_start},{old_lines} +{new_start},{new_lines} @@"),
        old_start,
        old_lines,
        new_start,
        new_lines,
        lines: parsed,
    }
}

pub fn file(path: &str, status: ChangeKind, hunks: Vec<Hunk>) -> FileDiff {
    let count = |kind: DiffLineKind| {
        hunks
            .iter()
            .flat_map(|hunk| &hunk.lines)
            .filter(|line| line.kind == kind)
            .count()
    };
    FileDiff {
        old_path: (status != ChangeKind::Added).then(|| path.to_owned()),
        new_path: (status != ChangeKind::Deleted).then(|| path.to_owned()),
        status,
        old_mode: None,
        new_mode: None,
        is_binary: false,
        truncated: false,
        ignores_whitespace: false,
        additions: count(DiffLineKind::Added),
        deletions: count(DiffLineKind::Removed),
        hunks,
    }
}
