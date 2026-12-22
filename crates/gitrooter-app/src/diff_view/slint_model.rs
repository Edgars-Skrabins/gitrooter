use std::cell::{Ref, RefCell};
use std::ops::Range;

use gitrooter_git::{ChangeKind, Diff, DiffLine, DiffLineKind};
use slint::{Model, ModelNotify, ModelRc, ModelTracker, SharedString, VecModel};

use crate::diff_view::line_limit::{MAX_SEGMENTS, displayed_part, is_long_line, truncation_marker};
use crate::diff_view::{
    DiffModel, DiffRow, FileEntry, HighlightSpan, HunkDecorations, HunkRef, LineDecoration,
    LineRef, LineSelection, TokenKind,
};
use crate::{
    DiffViewCell, DiffViewFile, DiffViewFileStatus, DiffViewLineKind, DiffViewRow, DiffViewRowKind,
    DiffViewSegment, DiffViewToken,
};

const TAB_WIDTH: usize = 4;
const MIN_GUTTER_DIGITS: usize = 3;

#[derive(Default)]
pub struct DiffRows {
    model: RefCell<Option<DiffModel>>,
    selection: RefCell<Option<LineSelection>>,
    notify: ModelNotify,
}

impl DiffRows {
    pub fn model(&self) -> Ref<'_, Option<DiffModel>> {
        self.model.borrow()
    }

    pub fn selection(&self) -> Ref<'_, Option<LineSelection>> {
        self.selection.borrow()
    }

    pub fn replace(&self, model: Option<DiffModel>) {
        *self.model.borrow_mut() = model;
        *self.selection.borrow_mut() = None;
        self.notify.reset();
    }

    pub fn update(&self, change: impl FnOnce(&mut DiffModel)) {
        if let Some(model) = self.model.borrow_mut().as_mut() {
            change(model);
        }
        self.notify.reset();
    }

    pub fn decorate(&self, hunk: HunkRef, decorations: HunkDecorations) {
        let rows = {
            let mut model = self.model.borrow_mut();
            let Some(model) = model.as_mut() else {
                return;
            };
            if !model.apply_decorations(hunk, decorations) {
                return;
            }
            hunk_rows(model, hunk)
        };
        self.notify_rows(rows);
    }

    pub fn set_selection(&self, selection: Option<LineSelection>) {
        let before = self.selection_rows();
        *self.selection.borrow_mut() = selection;
        let after = self.selection_rows();
        self.notify_rows(before);
        self.notify_rows(after);
    }

    fn selection_rows(&self) -> Range<usize> {
        let model = self.model.borrow();
        let selection = self.selection.borrow();
        let (Some(model), Some(selection)) = (model.as_ref(), selection.as_ref()) else {
            return 0..0;
        };
        let mut lines = selection.lines();
        let (Some(first), Some(last)) = (lines.next(), selection.lines().last()) else {
            return 0..0;
        };
        hunk_rows(model, first.hunk_ref()).start..hunk_rows(model, last.hunk_ref()).end
    }

    fn notify_rows(&self, rows: Range<usize>) {
        for row in rows {
            self.notify.row_changed(row);
        }
    }
}

impl Model for DiffRows {
    type Data = DiffViewRow;

    fn row_count(&self) -> usize {
        self.model
            .borrow()
            .as_ref()
            .map_or(0, |model| model.rows().len())
    }

    fn row_data(&self, row: usize) -> Option<DiffViewRow> {
        let model = self.model.borrow();
        let model = model.as_ref()?;
        let selection = self.selection.borrow();
        Some(view_row(model, model.row(row)?, selection.as_ref()))
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

pub fn view_row(model: &DiffModel, row: DiffRow, selection: Option<&LineSelection>) -> DiffViewRow {
    let file = row.file();
    let entry = &model.files()[file];
    let mut view = DiffViewRow {
        file: int(file),
        status: view_status(entry.status),
        ..DiffViewRow::default()
    };
    match row {
        DiffRow::FileHeader { .. } => {
            view.kind = DiffViewRowKind::FileHeader;
            view.title = entry.path.as_str().into();
            view.detail = renamed_from(entry).into();
            view.additions = int(entry.additions);
            view.deletions = int(entry.deletions);
            view.collapsed = entry.collapsed;
        }
        DiffRow::HunkHeader(hunk) => {
            view.kind = DiffViewRowKind::HunkHeader;
            view.hunk = int(hunk.hunk);
            view.title = model
                .hunk(hunk)
                .map(|hunk| hunk.header.as_str())
                .unwrap_or_default()
                .into();
        }
        DiffRow::LineEndings { hunk, change } => {
            view.kind = DiffViewRowKind::LineEndings;
            view.hunk = int(hunk.hunk);
            view.title = change.text().into();
        }
        DiffRow::Line(line) => {
            view.kind = DiffViewRowKind::Line;
            view.hunk = int(line.hunk);
            view.left = view_cell(model, Some(line), selection);
        }
        DiffRow::SplitLine { left, right, .. } => {
            view.kind = DiffViewRowKind::Line;
            view.hunk = int(left.or(right).map_or(0, |line| line.hunk));
            view.left = view_cell(model, left, selection);
            view.right = view_cell(model, right, selection);
        }
        DiffRow::Binary { .. } => {
            view.kind = DiffViewRowKind::Binary;
            view.title = "Binary file not shown".into();
        }
        DiffRow::Truncated { .. } => {
            view.kind = DiffViewRowKind::Truncated;
            view.title = "Diff too large to display".into();
        }
    }
    view
}

pub fn view_cell(
    model: &DiffModel,
    line: Option<LineRef>,
    selection: Option<&LineSelection>,
) -> DiffViewCell {
    let Some((line_ref, line)) = line.and_then(|line_ref| Some((line_ref, model.line(line_ref)?)))
    else {
        return DiffViewCell::default();
    };
    let segments = model
        .decoration(line_ref)
        .filter(|_| !is_long_line(&line.text))
        .map(|decoration| view_segments(&line.text, decoration))
        .filter(|segments| segments.len() <= MAX_SEGMENTS)
        .unwrap_or_default();
    DiffViewCell {
        kind: view_line_kind(line.kind),
        old_number: number(line.old_line),
        new_number: number(line.new_line),
        text: display_text(line).into(),
        segments: if segments.is_empty() {
            ModelRc::default()
        } else {
            ModelRc::new(VecModel::from(segments))
        },
        selected: selection.is_some_and(|selection| selection.contains(line_ref)),
    }
}

pub fn view_syntax(
    text: &str,
    spans: &[HighlightSpan],
    changes: &[Range<usize>],
) -> Vec<DiffViewSegment> {
    if is_long_line(text) {
        return Vec::new();
    }
    let decoration = LineDecoration {
        syntax: spans.to_vec(),
        changes: changes.to_vec(),
    };
    let segments = view_segments(text, &decoration);
    if segments.len() > MAX_SEGMENTS {
        return Vec::new();
    }
    segments
}

pub fn view_segments(text: &str, decoration: &LineDecoration) -> Vec<DiffViewSegment> {
    let mut bounds: Vec<usize> = decoration
        .syntax
        .iter()
        .map(|span| &span.range)
        .chain(&decoration.changes)
        .flat_map(|range| [range.start, range.end])
        .chain([0, text.len()])
        .filter(|bound| *bound <= text.len() && text.is_char_boundary(*bound))
        .collect();
    bounds.sort_unstable();
    bounds.dedup();
    let mut syntax: Vec<&HighlightSpan> = decoration.syntax.iter().collect();
    syntax.sort_by_key(|span| span.range.start);
    let mut changes: Vec<&Range<usize>> = decoration.changes.iter().collect();
    changes.sort_by_key(|range| range.start);
    let (mut next_span, mut next_change) = (0, 0);
    let mut pieces: Vec<(String, TokenKind, bool)> = Vec::new();
    let mut column = 0;
    for window in bounds.windows(2) {
        let (start, end) = (window[0], window[1]);
        while syntax
            .get(next_span)
            .is_some_and(|span| span.range.end <= start)
        {
            next_span += 1;
        }
        while changes
            .get(next_change)
            .is_some_and(|range| range.end <= start)
        {
            next_change += 1;
        }
        let kind = syntax
            .get(next_span)
            .filter(|span| span.range.contains(&start))
            .map_or(TokenKind::Plain, |span| span.kind);
        let changed = changes
            .get(next_change)
            .is_some_and(|range| range.contains(&start));
        let piece = expand_tabs(&text[start..end], &mut column);
        match pieces.last_mut() {
            Some((text, last_kind, last_changed))
                if *last_kind == kind && *last_changed == changed =>
            {
                text.push_str(&piece);
            }
            _ => pieces.push((piece, kind, changed)),
        }
    }
    pieces
        .into_iter()
        .map(|(text, kind, changed)| DiffViewSegment {
            text: text.into(),
            token: view_token(kind),
            changed,
        })
        .collect()
}

pub fn view_file(entry: &FileEntry) -> DiffViewFile {
    let (directory, name) = match entry.path.rsplit_once('/') {
        Some((directory, name)) => (directory, name),
        None => ("", entry.path.as_str()),
    };
    DiffViewFile {
        path: entry.path.as_str().into(),
        name: name.into(),
        directory: directory.into(),
        status: view_status(entry.status),
        additions: int(entry.additions),
        deletions: int(entry.deletions),
        binary: entry.is_binary,
        collapsed: entry.collapsed,
        row: int(entry.row_offset),
    }
}

pub fn view_status(status: ChangeKind) -> DiffViewFileStatus {
    match status {
        ChangeKind::Added => DiffViewFileStatus::Added,
        ChangeKind::Modified => DiffViewFileStatus::Modified,
        ChangeKind::Deleted => DiffViewFileStatus::Deleted,
        ChangeKind::Renamed => DiffViewFileStatus::Renamed,
        ChangeKind::Copied => DiffViewFileStatus::Copied,
        ChangeKind::TypeChanged => DiffViewFileStatus::TypeChanged,
        ChangeKind::Unmerged => DiffViewFileStatus::Unmerged,
    }
}

pub fn view_token(kind: TokenKind) -> DiffViewToken {
    match kind {
        TokenKind::Plain => DiffViewToken::Plain,
        TokenKind::Keyword => DiffViewToken::Keyword,
        TokenKind::String => DiffViewToken::String,
        TokenKind::Comment => DiffViewToken::Comment,
        TokenKind::Number => DiffViewToken::Number,
        TokenKind::Constant => DiffViewToken::Constant,
        TokenKind::Type => DiffViewToken::Type,
        TokenKind::Function => DiffViewToken::Function,
        TokenKind::Variable => DiffViewToken::Variable,
        TokenKind::Operator => DiffViewToken::Operator,
        TokenKind::Punctuation => DiffViewToken::Punctuation,
        TokenKind::Tag => DiffViewToken::Tag,
        TokenKind::Attribute => DiffViewToken::Attribute,
    }
}

pub fn view_line_kind(kind: DiffLineKind) -> DiffViewLineKind {
    match kind {
        DiffLineKind::Context => DiffViewLineKind::Context,
        DiffLineKind::Added => DiffViewLineKind::Added,
        DiffLineKind::Removed => DiffViewLineKind::Removed,
        DiffLineKind::NoNewline => DiffViewLineKind::NoNewline,
    }
}

pub fn display_text(line: &DiffLine) -> String {
    display_line(&line.text)
}

pub fn display_line(text: &str) -> String {
    let (shown, total) = displayed_part(text);
    let mut text = expand_tabs(shown, &mut 0);
    if let Some(total) = total {
        text.push_str(&truncation_marker(total));
    }
    text
}

pub fn max_columns(diff: &Diff) -> usize {
    diff.files
        .iter()
        .flat_map(|file| &file.hunks)
        .flat_map(|hunk| &hunk.lines)
        .map(|line| line_columns(&line.text))
        .max()
        .unwrap_or(0)
}

pub fn line_columns(text: &str) -> usize {
    match displayed_part(text) {
        (shown, Some(total)) => display_width(shown) + truncation_marker(total).chars().count(),
        (shown, None) => display_width(shown),
    }
}

pub fn gutter_digits(diff: &Diff) -> usize {
    diff.files
        .iter()
        .flat_map(|file| &file.hunks)
        .map(|hunk| (hunk.old_start + hunk.old_lines).max(hunk.new_start + hunk.new_lines))
        .max()
        .map_or(0, |largest| largest.to_string().len())
        .max(MIN_GUTTER_DIGITS)
}

pub fn hunk_rows(model: &DiffModel, hunk: HunkRef) -> Range<usize> {
    let rows = model.rows();
    let key = (hunk.file, hunk.hunk + 1);
    rows.partition_point(|row| row_key(row) < key)..rows.partition_point(|row| row_key(row) <= key)
}

pub fn int(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn row_key(row: &DiffRow) -> (usize, usize) {
    match row {
        DiffRow::FileHeader { file } => (*file, 0),
        DiffRow::HunkHeader(hunk) | DiffRow::LineEndings { hunk, .. } => (hunk.file, hunk.hunk + 1),
        DiffRow::Line(line) => (line.file, line.hunk + 1),
        DiffRow::SplitLine { file, left, right } => (
            *file,
            left.or(*right).map_or(usize::MAX, |line| line.hunk + 1),
        ),
        DiffRow::Binary { file } | DiffRow::Truncated { file } => (*file, usize::MAX),
    }
}

fn renamed_from(entry: &FileEntry) -> &str {
    match (&entry.old_path, entry.status) {
        (Some(old), ChangeKind::Renamed | ChangeKind::Copied) if *old != entry.path => old,
        _ => "",
    }
}

fn number(line: Option<usize>) -> SharedString {
    line.map(|line| line.to_string().into()).unwrap_or_default()
}

fn display_width(text: &str) -> usize {
    let mut column = 0;
    for character in text.chars() {
        column = advance(column, character);
    }
    column
}

fn advance(column: usize, character: char) -> usize {
    if character == '\t' {
        (column / TAB_WIDTH + 1) * TAB_WIDTH
    } else {
        column + 1
    }
}

fn expand_tabs(text: &str, column: &mut usize) -> String {
    if !text.contains('\t') {
        *column += text.chars().count();
        return text.to_owned();
    }
    let mut expanded = String::with_capacity(text.len());
    for character in text.chars() {
        let next = advance(*column, character);
        if character == '\t' {
            expanded.extend(std::iter::repeat_n(' ', next - *column));
        } else {
            expanded.push(character);
        }
        *column = next;
    }
    expanded
}

#[cfg(test)]
mod tests {
    use gitrooter_git::FileDiff;

    use super::*;
    use crate::diff_view::fixtures::{file, hunk};
    use crate::diff_view::{DiffLayout, HighlightSpan, Highlighter, decorate_file};

    fn sample() -> Diff {
        let mut renamed = file(
            "src/new.rs",
            ChangeKind::Renamed,
            vec![hunk(1, 1, &["-a", "+b"])],
        );
        renamed.old_path = Some("src/old.rs".to_owned());
        let binary = FileDiff {
            is_binary: true,
            ..file("logo.png", ChangeKind::Modified, Vec::new())
        };
        let truncated = FileDiff {
            truncated: true,
            ..file("big.txt", ChangeKind::Modified, Vec::new())
        };
        Diff {
            files: vec![
                file(
                    "src/a.rs",
                    ChangeKind::Modified,
                    vec![
                        hunk(8, 8, &[" \tlet x = 1;", "-let y = 2;", "+let y = 3;"]),
                        hunk(120, 121, &["+fn added() {}"]),
                    ],
                ),
                renamed,
                binary,
                truncated,
            ],
        }
    }

    fn rows(model: &DiffModel) -> Vec<DiffViewRow> {
        model
            .rows()
            .iter()
            .map(|row| view_row(model, *row, None))
            .collect()
    }

    fn texts(segments: &[DiffViewSegment]) -> Vec<(&str, DiffViewToken, bool)> {
        segments
            .iter()
            .map(|segment| (segment.text.as_str(), segment.token, segment.changed))
            .collect()
    }

    #[test]
    fn converts_unified_rows() {
        let model = DiffModel::new(sample(), DiffLayout::Unified);
        let rows = rows(&model);
        let kinds: Vec<DiffViewRowKind> = rows.iter().map(|row| row.kind).collect();
        assert_eq!(
            kinds,
            vec![
                DiffViewRowKind::FileHeader,
                DiffViewRowKind::HunkHeader,
                DiffViewRowKind::Line,
                DiffViewRowKind::Line,
                DiffViewRowKind::Line,
                DiffViewRowKind::HunkHeader,
                DiffViewRowKind::Line,
                DiffViewRowKind::FileHeader,
                DiffViewRowKind::HunkHeader,
                DiffViewRowKind::Line,
                DiffViewRowKind::Line,
                DiffViewRowKind::FileHeader,
                DiffViewRowKind::Binary,
                DiffViewRowKind::FileHeader,
                DiffViewRowKind::Truncated,
            ]
        );
        let header = &rows[0];
        assert_eq!(header.title.as_str(), "src/a.rs");
        assert_eq!((header.additions, header.deletions), (2, 1));
        assert_eq!(header.status, DiffViewFileStatus::Modified);
        assert_eq!(rows[1].title.as_str(), "@@ -8,2 +8,2 @@");
        assert_eq!((rows[5].file, rows[5].hunk), (0, 1));
        let context = &rows[2].left;
        assert_eq!(context.kind, DiffViewLineKind::Context);
        assert_eq!(
            (context.old_number.as_str(), context.new_number.as_str()),
            ("8", "8")
        );
        assert_eq!(context.text.as_str(), "    let x = 1;");
        assert_eq!(context.segments.row_count(), 0);
        let removed = &rows[3].left;
        assert_eq!(removed.kind, DiffViewLineKind::Removed);
        assert_eq!(
            (removed.old_number.as_str(), removed.new_number.as_str()),
            ("9", "")
        );
        assert_eq!(rows[6].left.new_number.as_str(), "121");
        assert_eq!(rows[7].detail.as_str(), "src/old.rs");
        assert_eq!(rows[7].status, DiffViewFileStatus::Renamed);
        assert_eq!(rows[0].detail.as_str(), "");
        assert_eq!(rows[12].title.as_str(), "Binary file not shown");
        assert_eq!(rows[14].title.as_str(), "Diff too large to display");
    }

    #[test]
    fn converts_split_rows_with_fillers() {
        let model = DiffModel::new(sample(), DiffLayout::SideBySide);
        let rows = rows(&model);
        assert_eq!(rows[2].left.text, rows[2].right.text);
        assert_eq!(rows[3].left.kind, DiffViewLineKind::Removed);
        assert_eq!(rows[3].right.kind, DiffViewLineKind::Added);
        assert_eq!(rows[3].right.text.as_str(), "let y = 3;");
        assert_eq!(rows[5].left.kind, DiffViewLineKind::None);
        assert_eq!(rows[5].left.text.as_str(), "");
        assert_eq!(rows[5].right.kind, DiffViewLineKind::Added);
        assert_eq!(rows[5].hunk, 1);
    }

    #[test]
    fn splits_segments_on_syntax_and_changes() {
        let decoration = LineDecoration {
            syntax: vec![
                HighlightSpan {
                    range: 0..3,
                    kind: TokenKind::Keyword,
                },
                HighlightSpan {
                    range: 3..10,
                    kind: TokenKind::Plain,
                },
            ],
            changes: std::iter::once(8..9).collect(),
        };
        let segments = view_segments("let y = 3;", &decoration);
        assert_eq!(
            texts(&segments),
            vec![
                ("let", DiffViewToken::Keyword, false),
                (" y = ", DiffViewToken::Plain, false),
                ("3", DiffViewToken::Plain, true),
                (";", DiffViewToken::Plain, false),
            ]
        );
    }

    #[test]
    fn expands_tabs_across_segments() {
        let decoration = LineDecoration {
            syntax: vec![
                HighlightSpan {
                    range: 0..2,
                    kind: TokenKind::Variable,
                },
                HighlightSpan {
                    range: 2..4,
                    kind: TokenKind::Comment,
                },
            ],
            changes: Vec::new(),
        };
        let segments = view_segments("ab\tc", &decoration);
        assert_eq!(
            texts(&segments),
            vec![
                ("ab", DiffViewToken::Variable, false),
                ("  c", DiffViewToken::Comment, false),
            ]
        );
        assert_eq!(display_width("ab\tc\t"), 8);
        assert_eq!(display_width("héllo"), 5);
    }

    #[test]
    fn ignores_ranges_off_char_boundaries() {
        let decoration = LineDecoration {
            syntax: vec![HighlightSpan {
                range: 0..6,
                kind: TokenKind::String,
            }],
            changes: vec![1..2, 2..40],
        };
        let segments = view_segments("é東x", &decoration);
        let joined: String = segments
            .iter()
            .map(|segment| segment.text.as_str())
            .collect();
        assert_eq!(joined, "é東x");
    }

    #[test]
    fn converts_file_entries() {
        let model = DiffModel::new(sample(), DiffLayout::Unified);
        let files: Vec<DiffViewFile> = model.files().iter().map(view_file).collect();
        assert_eq!(files[0].name.as_str(), "a.rs");
        assert_eq!(files[0].directory.as_str(), "src");
        assert_eq!(files[0].row, 0);
        assert_eq!(files[1].row, 7);
        assert_eq!(files[2].name.as_str(), "logo.png");
        assert_eq!(files[2].directory.as_str(), "");
        assert!(files[2].binary);
    }

    #[test]
    fn measures_columns_and_gutter() {
        let diff = sample();
        assert_eq!(max_columns(&diff), 14);
        assert_eq!(gutter_digits(&diff), 3);
        let wide = Diff {
            files: vec![file(
                "a.txt",
                ChangeKind::Modified,
                vec![hunk(12_345, 12_345, &[" x"])],
            )],
        };
        assert_eq!(gutter_digits(&wide), 5);
        assert_eq!(gutter_digits(&Diff::default()), 3);
    }

    #[test]
    fn truncates_long_lines_and_their_columns() {
        let long = format!("+{}", "\tx".repeat(3_000));
        let diff = Diff {
            files: vec![file("a.txt", ChangeKind::Added, vec![hunk(0, 1, &[&long])])],
        };
        let line = &diff.files[0].hunks[0].lines[0];
        let text = display_text(line);
        assert!(text.ends_with(" … line truncated (6000 chars)"));
        assert!(text.starts_with("    x   x"));
        assert_eq!(max_columns(&diff), text.chars().count());
        let decoration = LineDecoration {
            syntax: vec![HighlightSpan {
                range: 0..line.text.len(),
                kind: TokenKind::String,
            }],
            changes: Vec::new(),
        };
        let mut model = DiffModel::new(diff.clone(), DiffLayout::Unified);
        model.apply_decorations(
            HunkRef { file: 0, hunk: 0 },
            HunkDecorations {
                lines: vec![decoration],
            },
        );
        let cell = view_cell(
            &model,
            Some(LineRef {
                file: 0,
                hunk: 0,
                line: 0,
            }),
            None,
        );
        assert_eq!(cell.segments.row_count(), 0);
        assert_eq!(cell.text.as_str(), text);
    }

    #[test]
    fn finds_rows_of_a_hunk() {
        let unified = DiffModel::new(sample(), DiffLayout::Unified);
        assert_eq!(hunk_rows(&unified, HunkRef { file: 0, hunk: 0 }), 1..5);
        assert_eq!(hunk_rows(&unified, HunkRef { file: 0, hunk: 1 }), 5..7);
        assert_eq!(hunk_rows(&unified, HunkRef { file: 1, hunk: 0 }), 8..11);
        assert_eq!(hunk_rows(&unified, HunkRef { file: 2, hunk: 0 }), 12..12);
        let split = DiffModel::new(sample(), DiffLayout::SideBySide);
        assert_eq!(hunk_rows(&split, HunkRef { file: 0, hunk: 1 }), 4..6);
    }

    #[test]
    fn serves_rows_and_applies_decorations_and_selection() {
        let rows = DiffRows::default();
        assert_eq!(rows.row_count(), 0);
        assert!(rows.row_data(0).is_none());
        let diff = sample();
        rows.replace(Some(DiffModel::new(diff.clone(), DiffLayout::Unified)));
        assert_eq!(rows.row_count(), 15);
        assert_eq!(rows.row_data(3).unwrap().left.segments.row_count(), 0);
        let decorations = decorate_file(&Highlighter::new(), &diff.files[0]);
        rows.decorate(HunkRef { file: 0, hunk: 0 }, decorations[0].clone());
        let removed = rows.row_data(3).unwrap().left;
        assert!(removed.segments.row_count() > 1);
        assert_eq!(
            removed.segments.row_data(0).unwrap().token,
            DiffViewToken::Keyword
        );
        assert!(removed.segments.iter().any(|segment| segment.changed));
        assert_eq!(rows.row_data(6).unwrap().left.segments.row_count(), 0);
        let selection = LineSelection::from_lines([LineRef {
            file: 0,
            hunk: 0,
            line: 1,
        }]);
        rows.set_selection(selection);
        assert!(rows.row_data(3).unwrap().left.selected);
        assert!(!rows.row_data(4).unwrap().left.selected);
        rows.update(|model| model.set_layout(DiffLayout::SideBySide));
        assert!(rows.row_data(3).unwrap().left.selected);
        assert!(!rows.row_data(3).unwrap().right.selected);
        rows.replace(None);
        assert_eq!(rows.row_count(), 0);
        assert!(rows.selection().is_none());
    }
}
