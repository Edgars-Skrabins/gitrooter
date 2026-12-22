use crate::ref_names::check_revision;
use crate::text::{lossy, unquote};
use crate::{ChangeKind, CommitId, Repository, Result};

const DEFAULT_CONTEXT_LINES: usize = 3;
pub(crate) const MAX_FILE_BYTES: usize = 5 * 1024 * 1024;
const MAX_FILE_LINES: usize = 20_000;
const MAX_DIFF_BYTES: usize = 50 * 1024 * 1024;
const MAX_DIFF_LINES: usize = 200_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffTarget {
    WorkingTree { staged: bool },
    Commit(CommitId),
    Range { base: String, head: String },
    RangeWorkingTree { base: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffRequest {
    pub target: DiffTarget,
    pub path: Option<String>,
    pub original_path: Option<String>,
    pub context_lines: usize,
    pub ignore_whitespace: bool,
}

impl DiffRequest {
    pub fn new(target: DiffTarget) -> DiffRequest {
        DiffRequest {
            target,
            path: None,
            original_path: None,
            context_lines: DEFAULT_CONTEXT_LINES,
            ignore_whitespace: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Diff {
    pub files: Vec<FileDiff>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub status: ChangeKind,
    pub old_mode: Option<String>,
    pub new_mode: Option<String>,
    pub is_binary: bool,
    pub truncated: bool,
    pub ignores_whitespace: bool,
    pub additions: usize,
    pub deletions: usize,
    pub hunks: Vec<Hunk>,
}

impl FileDiff {
    pub fn path(&self) -> &str {
        self.new_path
            .as_deref()
            .or(self.old_path.as_deref())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub header: String,
    pub old_start: usize,
    pub old_lines: usize,
    pub new_start: usize,
    pub new_lines: usize,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
    pub raw: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
    NoNewline,
}

impl Repository {
    pub fn diff(&self, request: &DiffRequest) -> Result<Diff> {
        let mut args = diff_options(request);
        match &request.target {
            DiffTarget::WorkingTree { staged } => {
                if *staged {
                    args.push("--cached".to_owned());
                }
            }
            DiffTarget::Commit(id) => {
                args[0] = "show".to_owned();
                args.push("--format=".to_owned());
                args.push("--diff-merges=first-parent".to_owned());
                args.push("--end-of-options".to_owned());
                args.push(id.to_string());
            }
            DiffTarget::Range { base, head } => {
                check_revision(base)?;
                check_revision(head)?;
                args.push("--end-of-options".to_owned());
                args.push(format!("{base}...{head}"));
            }
            DiffTarget::RangeWorkingTree { base } => {
                args.push("--merge-base".to_owned());
                args.push("--end-of-options".to_owned());
                args.push(check_revision(base)?.to_owned());
            }
        }
        args.push("--".to_owned());
        args.extend(request.original_path.clone());
        args.extend(request.path.clone());
        let dir = match request.target {
            DiffTarget::WorkingTree { .. } | DiffTarget::RangeWorkingTree { .. } => {
                self.work_dir()?
            }
            DiffTarget::Commit(_) | DiffTarget::Range { .. } => self.command_dir(),
        };
        let mut parser = DiffParser::default();
        self.cli()
            .run_by_line(&dir, &args, |line| parser.line(line))?;
        let mut diff = parser.finish();
        for file in &mut diff.files {
            file.ignores_whitespace = request.ignore_whitespace;
        }
        Ok(diff)
    }
}

pub(crate) fn diff_options(request: &DiffRequest) -> Vec<String> {
    let mut args = vec![
        "diff".to_owned(),
        "--no-color".to_owned(),
        "--no-ext-diff".to_owned(),
        "--no-textconv".to_owned(),
        "-M".to_owned(),
        "--src-prefix=a/".to_owned(),
        "--dst-prefix=b/".to_owned(),
        format!("--unified={}", request.context_lines),
    ];
    if request.ignore_whitespace {
        args.push("--ignore-all-space".to_owned());
    }
    args
}

#[derive(Clone, Copy)]
struct Room {
    bytes: usize,
    lines: usize,
}

impl Room {
    const DIFF: Room = Room {
        bytes: MAX_DIFF_BYTES,
        lines: MAX_DIFF_LINES,
    };

    fn for_file(self) -> Room {
        Room {
            bytes: self.bytes.min(MAX_FILE_BYTES),
            lines: self.lines.min(MAX_FILE_LINES),
        }
    }
}

struct FileBuilder {
    diff: FileDiff,
    room: Room,
    is_combined: bool,
    bytes: usize,
    lines: usize,
    old_line: usize,
    new_line: usize,
    in_hunk: bool,
}

impl FileBuilder {
    fn new(
        old_path: Option<String>,
        new_path: Option<String>,
        is_combined: bool,
        room: Room,
    ) -> FileBuilder {
        FileBuilder {
            room,
            diff: FileDiff {
                old_path,
                new_path,
                status: if is_combined {
                    ChangeKind::Unmerged
                } else {
                    ChangeKind::Modified
                },
                old_mode: None,
                new_mode: None,
                is_binary: false,
                truncated: false,
                ignores_whitespace: false,
                additions: 0,
                deletions: 0,
                hunks: Vec::new(),
            },
            is_combined,
            bytes: 0,
            lines: 0,
            old_line: 0,
            new_line: 0,
            in_hunk: false,
        }
    }

    fn header_line(&mut self, line: &[u8]) {
        if let Some(path) = line.strip_prefix(b"--- ") {
            self.diff.old_path = diff_path(path, b"a/");
        } else if let Some(path) = line.strip_prefix(b"+++ ") {
            self.diff.new_path = diff_path(path, b"b/");
        } else if let Some(mode) = line.strip_prefix(b"new file mode ") {
            self.diff.status = ChangeKind::Added;
            self.diff.old_path = None;
            self.diff.new_mode = Some(lossy(mode));
        } else if let Some(mode) = line.strip_prefix(b"deleted file mode ") {
            self.diff.status = ChangeKind::Deleted;
            self.diff.new_path = None;
            self.diff.old_mode = Some(lossy(mode));
        } else if let Some(mode) = line.strip_prefix(b"old mode ") {
            self.diff.old_mode = Some(lossy(mode));
        } else if let Some(mode) = line.strip_prefix(b"new mode ") {
            self.diff.new_mode = Some(lossy(mode));
        } else if let Some(index) = line.strip_prefix(b"index ") {
            if let Some((_, mode)) = lossy(index).split_once(' ') {
                self.diff.old_mode.get_or_insert_with(|| mode.to_owned());
                self.diff.new_mode.get_or_insert_with(|| mode.to_owned());
            }
        } else if let Some(path) = line.strip_prefix(b"rename from ") {
            self.diff.status = ChangeKind::Renamed;
            self.diff.old_path = Some(unquote(path));
        } else if let Some(path) = line.strip_prefix(b"rename to ") {
            self.diff.new_path = Some(unquote(path));
        } else if let Some(path) = line.strip_prefix(b"copy from ") {
            self.diff.status = ChangeKind::Copied;
            self.diff.old_path = Some(unquote(path));
        } else if let Some(path) = line.strip_prefix(b"copy to ") {
            self.diff.new_path = Some(unquote(path));
        } else if line.starts_with(b"Binary files ") {
            self.diff.is_binary = true;
        }
    }

    fn hunk_header(&mut self, line: &[u8]) {
        let text = lossy(line);
        let marker = if self.is_combined { "@@@" } else { "@@" };
        let ranges: Vec<&str> = text
            .trim_start_matches(marker)
            .split(marker)
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .collect();
        let old = ranges
            .iter()
            .find(|range| range.starts_with('-'))
            .map_or((0, 0), |range| parse_range(&range[1..]));
        let new = ranges
            .iter()
            .find(|range| range.starts_with('+'))
            .map_or((0, 0), |range| parse_range(&range[1..]));
        self.old_line = old.0;
        self.new_line = new.0;
        self.in_hunk = true;
        self.track(line);
        if !self.diff.truncated {
            self.diff.hunks.push(Hunk {
                header: text,
                old_start: old.0,
                old_lines: old.1,
                new_start: new.0,
                new_lines: new.1,
                lines: Vec::new(),
            });
        }
    }

    fn hunk_line(&mut self, line: &[u8]) {
        let columns = if self.is_combined {
            self.combined_columns()
        } else {
            1
        };
        if line.first() == Some(&b'\\') {
            self.push_line(
                DiffLineKind::NoNewline,
                None,
                None,
                line.get(2..).unwrap_or_default(),
            );
            return;
        }
        let prefix = line.get(..columns).unwrap_or(line);
        let text = line.get(columns..).unwrap_or_default();
        let kind = if prefix.contains(&b'-') {
            DiffLineKind::Removed
        } else if prefix.contains(&b'+') {
            DiffLineKind::Added
        } else {
            DiffLineKind::Context
        };
        match kind {
            DiffLineKind::Removed => {
                self.diff.deletions += 1;
                let old_line = (!self.is_combined).then_some(self.old_line);
                self.old_line += 1;
                self.push_line(kind, old_line, None, text);
            }
            DiffLineKind::Added => {
                self.diff.additions += 1;
                let new_line = self.new_line;
                self.new_line += 1;
                self.push_line(kind, None, Some(new_line), text);
            }
            _ => {
                let old_line = (!self.is_combined).then_some(self.old_line);
                let new_line = self.new_line;
                self.old_line += 1;
                self.new_line += 1;
                self.push_line(kind, old_line, Some(new_line), text);
            }
        }
    }

    fn combined_columns(&self) -> usize {
        self.diff.hunks.last().map_or(2, |hunk| {
            hunk.header.chars().take_while(|c| *c == '@').count() - 1
        })
    }

    fn push_line(
        &mut self,
        kind: DiffLineKind,
        old_line: Option<usize>,
        new_line: Option<usize>,
        text: &[u8],
    ) {
        self.track(text);
        if self.diff.truncated {
            return;
        }
        if let Some(hunk) = self.diff.hunks.last_mut() {
            hunk.lines.push(DiffLine {
                kind,
                old_line,
                new_line,
                text: lossy(text.strip_suffix(b"\r").unwrap_or(text)),
                raw: text.to_vec(),
            });
        }
    }

    fn track(&mut self, line: &[u8]) {
        self.bytes += line.len() + 1;
        self.lines += 1;
        if !self.diff.truncated && (self.bytes > self.room.bytes || self.lines > self.room.lines) {
            self.diff.truncated = true;
            self.diff.hunks = Vec::new();
        }
    }
}

struct DiffParser {
    files: Vec<FileDiff>,
    current: Option<FileBuilder>,
    room: Room,
}

impl Default for DiffParser {
    fn default() -> DiffParser {
        DiffParser {
            files: Vec::new(),
            current: None,
            room: Room::DIFF,
        }
    }
}

impl DiffParser {
    fn line(&mut self, line: &[u8]) {
        if let Some(rest) = line.strip_prefix(b"diff --git ") {
            let (old_path, new_path) = git_header_paths(rest);
            self.start_file(old_path, new_path, false);
        } else if let Some(rest) = line
            .strip_prefix(b"diff --cc ")
            .or_else(|| line.strip_prefix(b"diff --combined "))
        {
            let path = Some(unquote(rest));
            self.start_file(path.clone(), path, true);
        } else if let Some(rest) = line.strip_prefix(b"* Unmerged path ") {
            let path = Some(unquote(rest));
            self.start_file(path.clone(), path, true);
            self.finish_file();
        } else if let Some(builder) = self.current.as_mut() {
            if line.starts_with(b"@@") {
                builder.hunk_header(line);
            } else if builder.in_hunk {
                builder.hunk_line(line);
            } else {
                builder.header_line(line);
            }
        }
    }

    fn start_file(
        &mut self,
        old_path: Option<String>,
        new_path: Option<String>,
        is_combined: bool,
    ) {
        self.finish_file();
        let room = self.room.for_file();
        self.current = Some(FileBuilder::new(old_path, new_path, is_combined, room));
    }

    fn finish_file(&mut self) {
        let Some(builder) = self.current.take() else {
            return;
        };
        if !builder.diff.truncated {
            self.room.bytes -= builder.bytes;
            self.room.lines -= builder.lines;
        }
        self.files.push(builder.diff);
    }

    fn finish(mut self) -> Diff {
        self.finish_file();
        Diff { files: self.files }
    }
}

pub(crate) fn parse_diff(output: &[u8]) -> Diff {
    let mut parser = DiffParser::default();
    for line in output
        .strip_suffix(b"\n")
        .unwrap_or(output)
        .split(|byte| *byte == b'\n')
    {
        parser.line(line);
    }
    parser.finish()
}

fn diff_path(path: &[u8], prefix: &[u8]) -> Option<String> {
    let path = path.strip_suffix(b"\t").unwrap_or(path);
    if path == b"/dev/null" {
        return None;
    }
    let path = unquote(path);
    let prefix = lossy(prefix);
    Some(path.strip_prefix(&prefix).unwrap_or(&path).to_owned())
}

fn git_header_paths(rest: &[u8]) -> (Option<String>, Option<String>) {
    if rest.first() == Some(&b'"') {
        let end = rest[1..]
            .windows(2)
            .position(|pair| pair[0] != b'\\' && pair[1] == b'"')
            .map_or(rest.len(), |position| position + 3);
        let (old, new) = rest.split_at(end.min(rest.len()));
        let new = new.strip_prefix(b" ").unwrap_or(new);
        return (diff_path(old, b"a/"), diff_path(new, b"b/"));
    }
    if rest.len() >= 5 && (rest.len() - 5).is_multiple_of(2) {
        let length = (rest.len() - 5) / 2;
        let old = &rest[..length + 2];
        let new = &rest[length + 3..];
        if old[2..] == new[2..] {
            return (diff_path(old, b"a/"), diff_path(new, b"b/"));
        }
    }
    match rest.windows(3).position(|window| window == b" b/") {
        Some(position) => (
            diff_path(&rest[..position], b"a/"),
            diff_path(&rest[position + 1..], b"b/"),
        ),
        None => (None, None),
    }
}

fn parse_range(range: &str) -> (usize, usize) {
    let (start, count) = range.split_once(',').unwrap_or((range, "1"));
    (start.parse().unwrap_or(0), count.parse().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modified_file_with_line_numbers() {
        let output = b"diff --git a/f.txt b/f.txt\nindex 1..2 100644\n--- a/f.txt\n+++ b/f.txt\n@@ -1,3 +1,3 @@ fn main\n a\n-b\n+c\n d\n";
        let diff = parse_diff(output);
        assert_eq!(diff.files.len(), 1);
        let file = &diff.files[0];
        assert_eq!(file.status, ChangeKind::Modified);
        assert_eq!(file.path(), "f.txt");
        assert_eq!((file.additions, file.deletions), (1, 1));
        let hunk = &file.hunks[0];
        assert_eq!(
            (
                hunk.old_start,
                hunk.old_lines,
                hunk.new_start,
                hunk.new_lines
            ),
            (1, 3, 1, 3)
        );
        assert_eq!(hunk.header, "@@ -1,3 +1,3 @@ fn main");
        let lines: Vec<(DiffLineKind, Option<usize>, Option<usize>, &str)> = hunk
            .lines
            .iter()
            .map(|line| (line.kind, line.old_line, line.new_line, line.text.as_str()))
            .collect();
        assert_eq!(
            lines,
            vec![
                (DiffLineKind::Context, Some(1), Some(1), "a"),
                (DiffLineKind::Removed, Some(2), None, "b"),
                (DiffLineKind::Added, None, Some(2), "c"),
                (DiffLineKind::Context, Some(3), Some(3), "d"),
            ]
        );
    }

    #[test]
    fn parses_removed_lines_that_look_like_headers() {
        let output = b"diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,2 +1 @@\n--- x\n keep\n";
        let diff = parse_diff(output);
        let hunk = &diff.files[0].hunks[0];
        assert_eq!(hunk.lines[0].kind, DiffLineKind::Removed);
        assert_eq!(hunk.lines[0].text, "-- x");
        assert_eq!(hunk.new_lines, 1);
    }

    #[test]
    fn parses_new_deleted_and_binary_files() {
        let output = b"diff --git a/new file.txt b/new file.txt\nnew file mode 100644\nindex 0..1\n--- /dev/null\n+++ b/new file.txt\t\n@@ -0,0 +1 @@\n+x\n\\ No newline at end of file\ndiff --git a/gone b/gone\ndeleted file mode 100644\nindex 1..0\n--- a/gone\n+++ /dev/null\n@@ -1 +0,0 @@\n-y\ndiff --git a/img.png b/img.png\nindex 1..2 100644\nBinary files a/img.png and b/img.png differ\n";
        let diff = parse_diff(output);
        assert_eq!(diff.files.len(), 3);
        assert_eq!(diff.files[0].status, ChangeKind::Added);
        assert_eq!(diff.files[0].old_path, None);
        assert_eq!(diff.files[0].new_path.as_deref(), Some("new file.txt"));
        assert_eq!(
            diff.files[0].hunks[0].lines[1].kind,
            DiffLineKind::NoNewline
        );
        assert_eq!(diff.files[1].status, ChangeKind::Deleted);
        assert_eq!(diff.files[1].new_path, None);
        assert_eq!(diff.files[1].deletions, 1);
        assert_eq!(diff.files[0].new_mode.as_deref(), Some("100644"));
        assert_eq!(diff.files[1].old_mode.as_deref(), Some("100644"));
        assert_eq!(diff.files[2].old_mode.as_deref(), Some("100644"));
        assert_eq!(diff.files[2].new_mode.as_deref(), Some("100644"));
        assert!(diff.files[2].is_binary);
        assert_eq!(diff.files[2].path(), "img.png");
        assert!(diff.files[2].hunks.is_empty());
    }

    #[test]
    fn parses_mode_changes() {
        let output = b"diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n";
        let file = &parse_diff(output).files[0];
        assert_eq!(file.old_mode.as_deref(), Some("100644"));
        assert_eq!(file.new_mode.as_deref(), Some("100755"));
    }

    #[test]
    fn parses_pure_renames() {
        let output = b"diff --git a/old name b/new name\nsimilarity index 100%\nrename from old name\nrename to new name\n";
        let diff = parse_diff(output);
        assert_eq!(diff.files[0].status, ChangeKind::Renamed);
        assert_eq!(diff.files[0].old_path.as_deref(), Some("old name"));
        assert_eq!(diff.files[0].new_path.as_deref(), Some("new name"));
    }

    #[test]
    fn parses_quoted_header_paths() {
        let (old, new) = git_header_paths(br#""a/caf\303\251 x" "b/caf\303\251 x""#);
        assert_eq!(old.as_deref(), Some("café x"));
        assert_eq!(new.as_deref(), Some("café x"));
    }

    #[test]
    fn parses_combined_conflict_diffs() {
        let output = b"diff --cc f.txt\nindex 1,2..0\n--- a/f.txt\n+++ b/f.txt\n@@@ -1,1 -1,1 +1,5 @@@\n++<<<<<<< HEAD\n +ours\n++=======\n+ theirs\n++>>>>>>> other\n";
        let diff = parse_diff(output);
        let file = &diff.files[0];
        assert_eq!(file.status, ChangeKind::Unmerged);
        assert_eq!(file.path(), "f.txt");
        assert_eq!(file.hunks[0].new_start, 1);
        assert_eq!(file.hunks[0].new_lines, 5);
        assert_eq!(file.hunks[0].lines.len(), 5);
        assert_eq!(file.hunks[0].lines[1].text, "ours");
        assert_eq!(file.hunks[0].lines[4].new_line, Some(5));
    }

    #[test]
    fn reports_unmerged_paths_without_hunks() {
        let diff = parse_diff(b"* Unmerged path f.txt\n");
        assert_eq!(diff.files[0].status, ChangeKind::Unmerged);
        assert!(diff.files[0].hunks.is_empty());
    }

    #[test]
    fn keeps_raw_line_bytes() {
        let output = b"diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1,2 @@\n one\r\n+na\xefve\r\n";
        let lines = &parse_diff(output).files[0].hunks[0].lines;
        assert_eq!(lines[0].text, "one");
        assert_eq!(lines[0].raw, b"one\r");
        assert_eq!(lines[1].text, "na\u{fffd}ve");
        assert_eq!(lines[1].raw, b"na\xefve\r");
    }

    #[test]
    fn truncates_large_files() {
        let mut output =
            b"diff --git a/big b/big\n--- a/big\n+++ b/big\n@@ -0,0 +1,25000 @@\n".to_vec();
        for _ in 0..25_000 {
            output.extend_from_slice(b"+line\n");
        }
        let diff = parse_diff(&output);
        assert!(diff.files[0].truncated);
        assert!(diff.files[0].hunks.is_empty());
        assert_eq!(diff.files[0].additions, 25_000);
    }

    #[test]
    fn files_beyond_the_total_limit_keep_their_counts() {
        const LINES: usize = 15_000;
        let complete = MAX_DIFF_LINES / LINES;
        let mut output = String::new();
        for number in 0..complete + 2 {
            output.push_str(&format!(
                "diff --git a/{number}.txt b/{number}.txt\n--- a/{number}.txt\n+++ b/{number}.txt\n@@ -0,0 +1,{LINES} @@\n"
            ));
            output.push_str(&"+line\n".repeat(LINES));
        }
        output
            .push_str("diff --git a/z.txt b/z.txt\n--- a/z.txt\n+++ b/z.txt\n@@ -0,0 +1 @@\n+z\n");
        let files = parse_diff(output.as_bytes()).files;
        assert_eq!(files.len(), complete + 3);
        for (number, file) in files.iter().enumerate().take(complete + 2) {
            assert_eq!(file.truncated, number >= complete, "{number}");
            assert_eq!(file.hunks.is_empty(), file.truncated);
            assert_eq!(file.additions, LINES);
        }
        let small = files.last().unwrap();
        assert_eq!((small.path(), small.truncated), ("z.txt", false));
    }
}
