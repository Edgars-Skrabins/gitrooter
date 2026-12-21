use std::cell::{Cell, RefCell};

use gitrooter_git::{CommitId, EdgeKind, GraphEdge, GraphRow, RefKind, RefLabel};
use slint::{Model, ModelNotify, ModelRc, ModelTracker, VecModel};

use crate::relative_time::{now_seconds, relative_time};
use crate::windows::repository::history::dates::absolute_date;
use crate::windows::repository::history::graph_paths::{GraphScale, lane_count, lane_paths};
use crate::{HistoryLanePath, HistoryRef, HistoryRow, PillKind};

const MAX_PILLS: usize = 3;
const HEAD_SEARCH_ROWS: usize = 500;

#[derive(Default)]
pub struct HistoryRows {
    commits: RefCell<Vec<GraphRow>>,
    changed_files: Cell<usize>,
    show_remotes: Cell<bool>,
    scale: Cell<GraphScale>,
    notify: ModelNotify,
}

impl HistoryRows {
    pub fn replace(&self, commits: Vec<GraphRow>) {
        *self.commits.borrow_mut() = commits;
        self.notify.reset();
    }

    pub fn append(&self, more: Vec<GraphRow>) {
        if more.is_empty() {
            return;
        }
        let start = self.row_count();
        let count = more.len();
        self.commits.borrow_mut().extend(more);
        self.notify.row_added(start, count);
    }

    pub fn set_changed_files(&self, files: usize) -> bool {
        let before = self.changed_files.replace(files);
        if (before > 0) != (files > 0) {
            self.notify.reset();
            return true;
        }
        if before != files {
            self.notify.row_changed(0);
        }
        false
    }

    pub fn set_show_remotes(&self, show: bool) {
        if self.show_remotes.replace(show) != show {
            self.notify.reset();
        }
    }

    pub fn set_scale(&self, scale: GraphScale) {
        if self.scale.replace(scale) != scale {
            self.notify.reset();
        }
    }

    pub fn show_remotes(&self) -> bool {
        self.show_remotes.get()
    }

    pub fn offset(&self) -> usize {
        usize::from(self.changed_files.get() > 0)
    }

    pub fn lane_count(&self) -> usize {
        self.commits
            .borrow()
            .iter()
            .map(|row| lane_count(row.column, &[], &row.edges))
            .max()
            .unwrap_or(0)
    }

    pub fn commit_count(&self) -> usize {
        self.commits.borrow().len()
    }

    pub fn ids(&self) -> Vec<CommitId> {
        self.commits
            .borrow()
            .iter()
            .map(|row| row.commit.id.clone())
            .collect()
    }

    pub fn is_uncommitted(&self, index: usize) -> bool {
        self.offset() == 1 && index == 0
    }

    pub fn index_of(&self, id: &CommitId) -> Option<usize> {
        self.commits
            .borrow()
            .iter()
            .position(|row| row.commit.id == *id)
            .map(|position| position + self.offset())
    }

    pub fn commit(&self, index: usize) -> Option<GraphRow> {
        let position = index.checked_sub(self.offset())?;
        self.commits.borrow().get(position).cloned()
    }

    pub fn visible_ref(&self, index: usize, ref_index: usize) -> Option<RefLabel> {
        let row = self.commit(index)?;
        visible_refs(&row, self.show_remotes.get())
            .get(ref_index)
            .map(|label| (*label).clone())
    }

    fn uncommitted_lane(&self) -> (usize, Vec<GraphEdge>) {
        let commits = self.commits.borrow();
        let head = commits
            .iter()
            .take(HEAD_SEARCH_ROWS)
            .position(|row| row.refs.iter().any(|label| label.is_head));
        match head.map(|position| (position, &commits[position])) {
            Some((0, row)) => (
                row.column,
                vec![GraphEdge {
                    from_column: row.column,
                    to_column: row.column,
                    colour: row.colour,
                    kind: EdgeKind::Straight,
                }],
            ),
            Some((_, row)) => (row.column, Vec::new()),
            None => (0, Vec::new()),
        }
    }
}

impl Model for HistoryRows {
    type Data = HistoryRow;

    fn row_count(&self) -> usize {
        self.commits.borrow().len() + self.offset()
    }

    fn row_data(&self, index: usize) -> Option<HistoryRow> {
        let offset = self.offset();
        if offset == 1 && index == 0 {
            let (column, below) = self.uncommitted_lane();
            return Some(uncommitted_row(
                self.changed_files.get(),
                column,
                &below,
                self.scale.get(),
            ));
        }
        let position = index.checked_sub(offset)?;
        let above = match position.checked_sub(1) {
            Some(previous) => self.commits.borrow().get(previous)?.edges.clone(),
            None if offset == 1 => self.uncommitted_lane().1,
            None => Vec::new(),
        };
        let commits = self.commits.borrow();
        Some(commit_row(
            commits.get(position)?,
            &above,
            now_seconds(),
            self.show_remotes.get(),
            self.scale.get(),
        ))
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

pub fn commit_row(
    row: &GraphRow,
    above: &[GraphEdge],
    now: i64,
    show_remotes: bool,
    scale: GraphScale,
) -> HistoryRow {
    let refs = visible_refs(row, show_remotes);
    let shown: Vec<HistoryRef> = refs
        .iter()
        .take(MAX_PILLS)
        .map(|label| history_ref(label))
        .collect();
    let paths: Vec<HistoryLanePath> = lane_paths(above, &row.edges, scale)
        .into_iter()
        .map(|path| HistoryLanePath {
            colour: count(path.colour),
            commands: path.commands.into(),
        })
        .collect();
    HistoryRow {
        uncommitted: false,
        id: row.commit.id.as_str().into(),
        short_id: row.commit.short_id.as_str().into(),
        subject: row.commit.subject.as_str().into(),
        author: row.commit.author_name.as_str().into(),
        initials: initials(&row.commit.author_name, &row.commit.author_email).into(),
        date: relative_time(now, row.commit.author_time.seconds).into(),
        date_tooltip: absolute_date(row.commit.author_time).into(),
        more_refs: count(refs.len().saturating_sub(MAX_PILLS)),
        refs: ModelRc::new(VecModel::from(shown)),
        paths: ModelRc::new(VecModel::from(paths)),
        lanes: count(lane_count(row.column, above, &row.edges)),
        column: count(row.column),
        colour: count(row.colour),
        merge: row.commit.parents.len() > 1,
        head: row.refs.iter().any(|label| label.is_head),
    }
}

pub fn uncommitted_row(
    files: usize,
    column: usize,
    below: &[GraphEdge],
    scale: GraphScale,
) -> HistoryRow {
    let subject = match files {
        1 => "Uncommitted changes (1 file)".to_owned(),
        files => format!("Uncommitted changes ({files} files)"),
    };
    let paths: Vec<HistoryLanePath> = lane_paths(&[], below, scale)
        .into_iter()
        .map(|path| HistoryLanePath {
            colour: count(path.colour),
            commands: path.commands.into(),
        })
        .collect();
    HistoryRow {
        uncommitted: true,
        subject: subject.into(),
        paths: ModelRc::new(VecModel::from(paths)),
        lanes: count(lane_count(column, &[], below)),
        column: count(column),
        ..HistoryRow::default()
    }
}

pub fn visible_refs(row: &GraphRow, show_remotes: bool) -> Vec<&RefLabel> {
    let mut refs: Vec<&RefLabel> = row
        .refs
        .iter()
        .filter(|label| show_remotes || label.kind != RefKind::RemoteBranch)
        .collect();
    refs.sort_by_key(|label| (!label.is_head, kind_order(label.kind)));
    refs
}

pub fn history_ref(label: &RefLabel) -> HistoryRef {
    HistoryRef {
        name: label.name.as_str().into(),
        kind: match label.kind {
            RefKind::Head => PillKind::Head,
            RefKind::LocalBranch => PillKind::Branch,
            RefKind::RemoteBranch => PillKind::Remote,
            RefKind::Tag => PillKind::Tag,
        },
        current: label.is_head,
    }
}

pub fn initials(name: &str, email: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let letters: String = match words.as_slice() {
        [] => email.chars().take(1).collect(),
        [only] => only.chars().take(1).collect(),
        [first, .., last] => first.chars().take(1).chain(last.chars().take(1)).collect(),
    };
    letters.to_uppercase()
}

fn kind_order(kind: RefKind) -> u8 {
    match kind {
        RefKind::Head => 0,
        RefKind::LocalBranch => 1,
        RefKind::RemoteBranch => 2,
        RefKind::Tag => 3,
    }
}

fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use gitrooter_git::{CommitSummary, Timestamp};

    use super::*;

    const NOW: i64 = 1_700_000_000;

    fn id(digit: char) -> CommitId {
        digit.to_string().repeat(40).parse().unwrap()
    }

    fn label(name: &str, kind: RefKind, is_head: bool) -> RefLabel {
        RefLabel {
            name: name.to_owned(),
            kind,
            is_head,
        }
    }

    fn straight(column: usize, colour: usize) -> GraphEdge {
        GraphEdge {
            from_column: column,
            to_column: column,
            colour,
            kind: EdgeKind::Straight,
        }
    }

    fn graph_row(
        digit: char,
        parents: usize,
        refs: Vec<RefLabel>,
        edges: Vec<GraphEdge>,
    ) -> GraphRow {
        let id = id(digit);
        GraphRow {
            commit: CommitSummary {
                short_id: id.short().to_owned(),
                id,
                parents: (0..parents).map(|_| self::id('f')).collect(),
                author_name: "Ada Lovelace".to_owned(),
                author_email: "ada@example.com".to_owned(),
                author_time: Timestamp {
                    seconds: NOW - 3 * 3_600,
                    offset_seconds: 0,
                },
                subject: format!("commit {digit}"),
            },
            refs,
            column: 0,
            colour: 0,
            edges,
        }
    }

    #[test]
    fn converts_a_commit_into_a_row() {
        let row = graph_row(
            'a',
            2,
            vec![
                label("v1.0", RefKind::Tag, false),
                label("origin/main", RefKind::RemoteBranch, false),
                label("main", RefKind::LocalBranch, true),
            ],
            vec![straight(0, 0)],
        );
        let view = commit_row(
            &row,
            &[straight(0, 0), straight(1, 2)],
            NOW,
            true,
            GraphScale::default(),
        );
        assert_eq!(view.id.as_str(), "a".repeat(40));
        assert_eq!(view.short_id.as_str(), "aaaaaaa");
        assert_eq!(view.subject.as_str(), "commit a");
        assert_eq!(view.author.as_str(), "Ada Lovelace");
        assert_eq!(view.initials.as_str(), "AL");
        assert_eq!(view.date.as_str(), "3 hours ago");
        assert_eq!(view.date_tooltip.as_str(), "2023-11-14 19:13 +0000");
        assert!(view.merge);
        assert!(view.head);
        assert!(!view.uncommitted);
        assert_eq!(view.lanes, 2);
        let names: Vec<String> = view
            .refs
            .iter()
            .map(|label| label.name.to_string())
            .collect();
        assert_eq!(names, ["main", "origin/main", "v1.0"]);
        assert!(view.refs.row_data(0).unwrap().current);
        assert_eq!(view.refs.row_data(1).unwrap().kind, PillKind::Remote);
        assert_eq!(view.paths.row_count(), 2);
        assert_eq!(view.more_refs, 0);
    }

    #[test]
    fn hides_remote_refs_and_caps_the_pills() {
        let row = graph_row(
            'b',
            1,
            vec![
                label("origin/a", RefKind::RemoteBranch, false),
                label("t1", RefKind::Tag, false),
                label("a", RefKind::LocalBranch, false),
                label("b", RefKind::LocalBranch, false),
                label("c", RefKind::LocalBranch, false),
            ],
            Vec::new(),
        );
        let hidden = commit_row(&row, &[], NOW, false, GraphScale::default());
        assert_eq!(hidden.refs.row_count(), 3);
        assert_eq!(hidden.more_refs, 1);
        let names: Vec<String> = visible_refs(&row, false)
            .iter()
            .map(|label| label.name.clone())
            .collect();
        assert_eq!(names, ["a", "b", "c", "t1"]);
        assert_eq!(
            commit_row(&row, &[], NOW, true, GraphScale::default()).more_refs,
            2
        );
        assert!(!hidden.merge);
        assert!(!hidden.head);
    }

    #[test]
    fn initials_come_from_the_first_and_last_names() {
        assert_eq!(initials("Ada Lovelace", "a@x"), "AL");
        assert_eq!(initials("grace brewster murray hopper", "g@x"), "GH");
        assert_eq!(initials("linus", "l@x"), "L");
        assert_eq!(initials("  ", "zed@x"), "Z");
        assert_eq!(initials("", ""), "");
    }

    #[test]
    fn the_uncommitted_row_joins_the_head_lane() {
        let rows = HistoryRows::default();
        rows.replace(vec![
            graph_row(
                'a',
                1,
                vec![label("main", RefKind::LocalBranch, true)],
                vec![straight(0, 0)],
            ),
            graph_row('b', 0, Vec::new(), Vec::new()),
        ]);
        assert_eq!(rows.row_count(), 2);
        assert!(rows.set_changed_files(3));
        assert_eq!(rows.row_count(), 3);
        let top = rows.row_data(0).unwrap();
        assert!(top.uncommitted);
        assert_eq!(top.subject.as_str(), "Uncommitted changes (3 files)");
        assert_eq!(
            top.paths.row_data(0).unwrap().commands.as_str(),
            "M 0.5 0.5 L 0.5 1"
        );
        let first = rows.row_data(1).unwrap();
        assert_eq!(
            first.paths.row_data(0).unwrap().commands.as_str(),
            "M 0.5 0 L 0.5 0.5 M 0.5 0.5 L 0.5 1"
        );
        assert!(rows.is_uncommitted(0));
        assert_eq!(rows.index_of(&id('b')), Some(2));
        assert_eq!(rows.commit(2).unwrap().commit.id, id('b'));
        assert!(!rows.set_changed_files(4));
        assert!(rows.set_changed_files(0));
        assert_eq!(rows.index_of(&id('b')), Some(1));
        assert!(rows.commit(5).is_none());
    }

    #[test]
    fn appended_pages_continue_the_lanes() {
        let rows = HistoryRows::default();
        rows.replace(vec![graph_row(
            'a',
            1,
            Vec::new(),
            vec![straight(0, 0), straight(1, 1)],
        )]);
        rows.append(vec![graph_row('b', 1, Vec::new(), Vec::new())]);
        let second = rows.row_data(1).unwrap();
        assert_eq!(second.lanes, 2);
        let commands: Vec<String> = second
            .paths
            .iter()
            .map(|path| path.commands.to_string())
            .collect();
        assert_eq!(commands, ["M 0.5 0 L 0.5 0.5", "M 1.5 0 L 1.5 0.5"]);
        assert_eq!(rows.commit_count(), 2);
    }

    #[test]
    fn visible_refs_follow_the_remote_toggle() {
        let rows = HistoryRows::default();
        rows.set_show_remotes(false);
        rows.replace(vec![graph_row(
            'a',
            1,
            vec![
                label("origin/main", RefKind::RemoteBranch, false),
                label("main", RefKind::LocalBranch, false),
            ],
            Vec::new(),
        )]);
        assert_eq!(rows.visible_ref(0, 0).unwrap().name, "main");
        assert!(rows.visible_ref(0, 1).is_none());
        rows.set_show_remotes(true);
        assert_eq!(rows.visible_ref(0, 1).unwrap().name, "origin/main");
        assert!(rows.show_remotes());
    }
}
