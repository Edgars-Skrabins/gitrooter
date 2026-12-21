use std::cell::RefCell;
use std::sync::Arc;

use gitrooter_git::{Blame, BlameCommit};
use slint::{Model, ModelNotify, ModelRc, ModelTracker, VecModel};

use crate::BlameRow;
use crate::diff_view::{HighlightSpan, display_line, view_syntax};
use crate::model_index::count;
use crate::relative_time::{now_seconds, relative_time_short};
use crate::windows::repository::history::absolute_date;

const UNCOMMITTED: &str = "Not committed yet";

#[derive(Default)]
pub struct BlameRows {
    blame: RefCell<Arc<Blame>>,
    spans: RefCell<Vec<Vec<HighlightSpan>>>,
    notify: ModelNotify,
}

impl BlameRows {
    pub fn shows(&self, blame: &Blame) -> bool {
        **self.blame.borrow() == *blame
    }

    pub fn replace(&self, blame: Arc<Blame>) {
        *self.blame.borrow_mut() = blame;
        self.spans.borrow_mut().clear();
        self.notify.reset();
    }

    pub fn colour(&self, blame: &Arc<Blame>, spans: Vec<Vec<HighlightSpan>>) {
        if !Arc::ptr_eq(&self.blame.borrow(), blame) {
            return;
        }
        *self.spans.borrow_mut() = spans;
        for row in 0..self.row_count() {
            self.notify.row_changed(row);
        }
    }

    pub fn commit(&self, row: usize) -> Option<BlameCommit> {
        let blame = self.blame.borrow();
        let line = blame.lines.get(row)?;
        blame.commits.get(line.commit).cloned()
    }
}

impl Model for BlameRows {
    type Data = BlameRow;

    fn row_count(&self) -> usize {
        self.blame.borrow().lines.len()
    }

    fn row_data(&self, row: usize) -> Option<BlameRow> {
        let blame = self.blame.borrow();
        let line = blame.lines.get(row)?;
        let commit = blame.commits.get(line.commit)?;
        let starts_block = row == 0 || blame.lines[row - 1].commit != line.commit;
        let segments = self
            .spans
            .borrow()
            .get(row)
            .map(|spans| view_syntax(&line.text, spans, &[]))
            .unwrap_or_default();
        Some(BlameRow {
            number: count(row + 1),
            text: display_line(&line.text).into(),
            segments: ModelRc::new(VecModel::from(segments)),
            starts_block,
            uncommitted: commit.id.is_none(),
            short_id: commit.id.as_ref().map_or("", |id| id.short()).into(),
            author: if commit.id.is_some() {
                commit.author.name.as_str().into()
            } else {
                UNCOMMITTED.into()
            },
            age: if commit.id.is_some() {
                relative_time_short(now_seconds(), commit.author.time.seconds).into()
            } else {
                "".into()
            },
            tooltip: tooltip(commit).into(),
            heat: heat(&blame.commits, commit),
            has_previous: commit.previous.is_some(),
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

fn tooltip(commit: &BlameCommit) -> String {
    match &commit.id {
        Some(_) => format!(
            "{}\n{}, {}",
            commit.subject,
            commit.author.name,
            absolute_date(commit.author.time)
        ),
        None => UNCOMMITTED.to_owned(),
    }
}

fn heat(commits: &[BlameCommit], commit: &BlameCommit) -> f32 {
    let committed = commits.iter().filter(|commit| commit.id.is_some());
    let times = committed.map(|commit| commit.author.time.seconds);
    let (Some(oldest), Some(newest)) = (times.clone().min(), times.max()) else {
        return 0.0;
    };
    if oldest == newest {
        return 1.0;
    }
    let age = commit.author.time.seconds.clamp(oldest, newest) - oldest;
    age as f32 / (newest - oldest) as f32
}

#[cfg(test)]
mod tests {
    use gitrooter_git::{BlameLine, Signature, Timestamp};

    use super::*;

    fn commit(digit: Option<char>, seconds: i64) -> BlameCommit {
        BlameCommit {
            id: digit.map(|digit| digit.to_string().repeat(40).parse().unwrap()),
            author: Signature {
                name: "Ada".to_owned(),
                email: "ada@example.com".to_owned(),
                time: Timestamp {
                    seconds,
                    offset_seconds: 0,
                },
            },
            subject: "subject".to_owned(),
            path: "a.txt".to_owned(),
            previous: None,
        }
    }

    fn rows(commits: Vec<BlameCommit>, lines: &[usize]) -> Vec<BlameRow> {
        let model = BlameRows::default();
        model.replace(Arc::new(Blame {
            commits,
            lines: lines
                .iter()
                .map(|commit| BlameLine {
                    commit: *commit,
                    text: "\tx".to_owned(),
                })
                .collect(),
            is_binary: false,
        }));
        model.iter().collect()
    }

    #[test]
    fn blocks_start_where_the_commit_changes() {
        let commits = vec![commit(Some('a'), 100), commit(None, 900)];
        let rows = rows(commits, &[0, 0, 1, 0]);
        let starts: Vec<bool> = rows.iter().map(|row| row.starts_block).collect();
        assert_eq!(starts, [true, false, true, true]);
        assert!(rows[2].uncommitted);
        assert_eq!(rows[2].author, UNCOMMITTED);
        assert_eq!(rows[0].text, "    x");
    }

    #[test]
    fn newer_commits_are_hotter() {
        let commits = vec![
            commit(Some('a'), 100),
            commit(Some('b'), 300),
            commit(Some('c'), 200),
        ];
        let rows = rows(commits, &[0, 1, 2]);
        let heat: Vec<f32> = rows.iter().map(|row| row.heat).collect();
        assert_eq!(heat, [0.0, 1.0, 0.5]);
    }
}
