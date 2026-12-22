use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use gix::ObjectId;
use gix::objs::{CommitRef, Data, Find, WriteTo};
use gix::traverse::commit::simple::CommitTimeOrder;
use gix::traverse::commit::{Info, Simple, simple, topo};

use crate::graph::{EdgeKind, GraphEdge, LaneLayout, Placement};
use crate::log::{Filter, GraphRow, LogQuery, RefLabel, ref_labels, start_tips, summarize};
use crate::{CancelFlag, Error, Repository, Result};

const OBJECT_CACHE_BYTES: usize = 16 * 1024 * 1024;
const REPORT_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LogPart {
    pub previous_edges: Option<Vec<GraphEdge>>,
    pub rows: Vec<GraphRow>,
}

impl LogPart {
    pub fn append_to(self, rows: &mut Vec<GraphRow>) {
        if let (Some(edges), Some(row)) = (self.previous_edges, rows.last_mut()) {
            row.edges = edges;
        }
        rows.extend(self.rows);
    }
}

pub struct LogReader {
    repository: Repository,
    tips: Vec<ObjectId>,
    labels: HashMap<ObjectId, Vec<RefLabel>>,
    filter: Option<Filter>,
    order: Order,
    position: usize,
    is_finished: bool,
    walk: Option<Walk>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    CommitTime,
    Date,
}

impl Repository {
    pub fn read_log(&self, query: &LogQuery) -> Result<LogReader> {
        let repo = self.gix();
        let tips = start_tips(&repo, query)?;
        Ok(LogReader {
            labels: ref_labels(&repo)?,
            filter: Filter::from_query(query),
            order: match repo.commit_graph_if_enabled() {
                Ok(Some(_)) => Order::Date,
                _ => Order::CommitTime,
            },
            position: query.skip,
            is_finished: tips.is_empty(),
            walk: None,
            repository: self.clone(),
            tips,
        })
    }
}

impl LogReader {
    pub fn read(
        &mut self,
        limit: usize,
        cancel: &CancelFlag,
        report: impl FnMut(LogPart),
    ) -> Result<bool> {
        if self.is_finished {
            return Ok(false);
        }
        let mut parts = Parts {
            next: LogPart::default(),
            reported_at: None,
            is_gradual: self.filter.is_some(),
            report,
        };
        let walk = match self.read_rows(limit, cancel, &mut parts) {
            Err(_) if cancel.is_cancelled() => return Err(Error::Cancelled),
            walk => walk?,
        };
        self.position += limit;
        self.is_finished = walk.current.is_none();
        self.walk = (!self.is_finished).then_some(walk);
        parts.report();
        Ok(!self.is_finished)
    }

    pub fn release(&mut self) {
        self.walk = None;
    }

    fn read_rows(
        &mut self,
        limit: usize,
        cancel: &CancelFlag,
        parts: &mut Parts<impl FnMut(LogPart)>,
    ) -> Result<Walk> {
        loop {
            let mut walk = match self.walk.take() {
                Some(walk) => {
                    walk.source.lock().cancel = cancel.clone();
                    walk
                }
                None => self.start_walk(cancel)?,
            };
            self.fill(&mut walk, limit, cancel, parts)?;
            if self.order == Order::Date || !walk.layout.is_out_of_order() {
                return Ok(walk);
            }
            self.order = Order::Date;
            parts.next = LogPart::default();
        }
    }

    fn start_walk(&self, cancel: &CancelFlag) -> Result<Walk> {
        let mut walk = Walk::new(&self.repository, self.tips.clone(), self.order, cancel)?;
        let filter = self.filter.as_ref();
        walk.advance(filter, cancel, || {})?;
        for _ in 0..self.position {
            if walk.current.is_none() {
                break;
            }
            walk.advance(filter, cancel, || {})?;
        }
        Ok(walk)
    }

    fn fill(
        &self,
        walk: &mut Walk,
        limit: usize,
        cancel: &CancelFlag,
        parts: &mut Parts<impl FnMut(LogPart)>,
    ) -> Result<()> {
        for _ in 0..limit {
            let Some((id, placement)) = walk.current else {
                break;
            };
            parts.next.rows.push(GraphRow {
                commit: summarize(&walk.source.lock().repo.find_commit(id)?)?,
                refs: self.labels.get(&id).cloned().unwrap_or_default(),
                column: placement.column,
                colour: placement.colour,
                edges: Vec::new(),
            });
            let edges = walk.advance(self.filter.as_ref(), cancel, || parts.report_if_due())?;
            match parts.next.rows.last_mut() {
                Some(row) => row.edges = edges,
                None => parts.next.previous_edges = Some(edges),
            }
        }
        Ok(())
    }
}

struct Parts<R> {
    next: LogPart,
    reported_at: Option<Instant>,
    is_gradual: bool,
    report: R,
}

impl<R: FnMut(LogPart)> Parts<R> {
    fn report_if_due(&mut self) {
        let is_due = self.is_gradual
            && !self.next.rows.is_empty()
            && self
                .reported_at
                .is_none_or(|reported_at| reported_at.elapsed() >= REPORT_INTERVAL);
        if is_due {
            self.report();
        }
    }

    fn report(&mut self) {
        if self.next != LogPart::default() {
            (self.report)(std::mem::take(&mut self.next));
            self.reported_at = Some(Instant::now());
        }
    }
}

struct Walk {
    source: Source,
    commits: Box<dyn Iterator<Item = gix::Result<Info>> + Send>,
    layout: LaneLayout<ObjectId>,
    current: Option<(ObjectId, Placement)>,
}

impl Walk {
    fn new(
        repository: &Repository,
        tips: Vec<ObjectId>,
        order: Order,
        cancel: &CancelFlag,
    ) -> Result<Walk> {
        let mut repo = repository.gix();
        repo.object_cache_size_if_unset(OBJECT_CACHE_BYTES);
        let commit_graph = repo.commit_graph_if_enabled().ok().flatten();
        let source = Source {
            shallow: repo.shallow_commits()?,
            opened: Arc::new(Mutex::new(Opened {
                repo,
                cancel: cancel.clone(),
            })),
        };
        let commits: Box<dyn Iterator<Item = gix::Result<Info>> + Send> = match order {
            Order::CommitTime => Box::new(
                Simple::new(tips, source.clone())
                    .sorting(simple::Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))?
                    .commit_graph(commit_graph),
            ),
            Order::Date => Box::new(
                topo::Builder::new(source.clone())
                    .with_tips(tips)
                    .sorting(topo::Sorting::DateOrder)
                    .with_commit_graph(commit_graph)
                    .build()?,
            ),
        };
        Ok(Walk {
            source,
            commits,
            layout: LaneLayout::new(),
            current: None,
        })
    }

    fn advance(
        &mut self,
        filter: Option<&Filter>,
        cancel: &CancelFlag,
        mut visited: impl FnMut(),
    ) -> Result<Vec<GraphEdge>> {
        let had_row = self.current.take().is_some();
        for info in self.commits.by_ref() {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            visited();
            let info = info?;
            let Some(filter) = filter else {
                let (placement, edges) = self.layout.place(&info.id, &info.parent_ids);
                self.current = Some((info.id, placement));
                return Ok(edges.unwrap_or_default());
            };
            let opened = self.source.lock();
            if filter.matches(&opened.repo, &opened.repo.find_commit(info.id)?)? {
                self.current = Some((info.id, FIRST_LANE));
                return Ok(if had_row { vec![STRAIGHT] } else { Vec::new() });
            }
        }
        Ok(self.layout.finish())
    }
}

const FIRST_LANE: Placement = Placement {
    column: 0,
    colour: 0,
};

const STRAIGHT: GraphEdge = GraphEdge {
    from_column: 0,
    to_column: 0,
    colour: 0,
    kind: EdgeKind::Straight,
};

struct Opened {
    repo: gix::Repository,
    cancel: CancelFlag,
}

#[derive(Clone)]
struct Source {
    opened: Arc<Mutex<Opened>>,
    shallow: Option<gix::shallow::Commits>,
}

impl Source {
    fn lock(&self) -> MutexGuard<'_, Opened> {
        self.opened.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_shallow(&self, id: &gix::oid) -> bool {
        self.shallow
            .as_ref()
            .is_some_and(|commits| commits.binary_search(&id.to_owned()).is_ok())
    }
}

impl Find for Source {
    fn try_find<'a>(
        &self,
        id: &gix::oid,
        buffer: &'a mut Vec<u8>,
    ) -> gix::Result<Option<Data<'a>>> {
        let opened = self.lock();
        if opened.cancel.is_cancelled() {
            return Err(gix::error::message("the walk was cancelled").into());
        }
        if !self.is_shallow(id) {
            return opened.repo.objects.try_find(id, buffer);
        }
        let Some(data) = opened.repo.objects.try_find(id, buffer)? else {
            return Ok(None);
        };
        let (kind, object_hash) = (data.kind, data.object_hash);
        if kind.is_commit() {
            let mut commit = CommitRef::from_bytes(data.data, object_hash)?;
            commit.parents.clear();
            let mut without_parents = Vec::new();
            commit
                .write_to(&mut without_parents)
                .map_err(gix::Error::from_error)?;
            drop(commit);
            *buffer = without_parents;
        }
        Ok(Some(Data {
            kind,
            object_hash,
            data: buffer,
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn a_date_ordered_walk_stops_before_its_first_row() {
        let dir = tempfile::tempdir().unwrap();
        for args in [
            &["init", "-q"][..],
            &["config", "user.name", "Test User"],
            &["config", "user.email", "test@example.com"],
            &["commit", "-q", "--allow-empty", "-m", "first"],
            &["commit", "-q", "--allow-empty", "-m", "second"],
        ] {
            let status = Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .status()
                .unwrap();
            assert!(status.success());
        }
        let repository = Repository::open(dir.path()).unwrap();
        let tips = vec![repository.gix().head_id().unwrap().detach()];
        let cancel = CancelFlag::new();
        assert!(Walk::new(&repository, tips.clone(), Order::Date, &cancel).is_ok());
        cancel.cancel();
        assert!(Walk::new(&repository, tips, Order::Date, &cancel).is_err());
    }
}
