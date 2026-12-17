use std::collections::{HashMap, HashSet};

use gix::refs::Category;
use gix::revision::walk::Sorting;
use gix::traverse::commit::simple::CommitTimeOrder;

use crate::graph::{EdgeKind, GraphEdge, LaneLayout, Placement};
use crate::text::lossy;
use crate::{CommitId, Error, Repository, Result, Timestamp};

const DEFAULT_LIMIT: usize = 500;
const OBJECT_CACHE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogQuery {
    pub start: Vec<String>,
    pub skip: usize,
    pub limit: usize,
    pub path: Option<String>,
    pub search: Option<String>,
}

impl Default for LogQuery {
    fn default() -> LogQuery {
        LogQuery {
            start: Vec::new(),
            skip: 0,
            limit: DEFAULT_LIMIT,
            path: None,
            search: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogPage {
    pub rows: Vec<GraphRow>,
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    pub commit: CommitSummary,
    pub refs: Vec<RefLabel>,
    pub column: usize,
    pub colour: usize,
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitSummary {
    pub id: CommitId,
    pub short_id: String,
    pub parents: Vec<CommitId>,
    pub author_name: String,
    pub author_email: String,
    pub author_time: Timestamp,
    pub subject: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefKind {
    Head,
    LocalBranch,
    RemoteBranch,
    Tag,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RefLabel {
    pub name: String,
    pub kind: RefKind,
    pub is_head: bool,
}

struct Filter {
    path: Option<String>,
    search: Option<String>,
}

impl Filter {
    fn from_query(query: &LogQuery) -> Option<Filter> {
        let path = query
            .path
            .as_deref()
            .map(|path| path.replace('\\', "/").trim_matches('/').to_owned())
            .filter(|path| !path.is_empty());
        let search = query
            .search
            .as_deref()
            .map(|search| search.trim().to_lowercase())
            .filter(|search| !search.is_empty());
        (path.is_some() || search.is_some()).then_some(Filter { path, search })
    }

    fn matches(&self, repo: &gix::Repository, commit: &gix::Commit<'_>) -> Result<bool> {
        if let Some(search) = &self.search
            && !matches_search(commit, search)?
        {
            return Ok(false);
        }
        match &self.path {
            Some(path) => touches_path(repo, commit, path),
            None => Ok(true),
        }
    }
}

impl Repository {
    pub fn log(&self, query: &LogQuery) -> Result<LogPage> {
        let mut repo = self.gix();
        repo.object_cache_size_if_unset(OBJECT_CACHE_BYTES);
        let tips = start_tips(&repo, query)?;
        if tips.is_empty() {
            return Ok(LogPage {
                rows: Vec::new(),
                has_more: false,
            });
        }
        let labels = ref_labels(&repo)?;
        let filter = Filter::from_query(query);
        let sorting = match repo.commit_graph_if_enabled() {
            Ok(Some(_)) => Sorting::DateOrder,
            _ => Sorting::ByCommitTime(CommitTimeOrder::NewestFirst),
        };
        let walk = Walk {
            repo: &repo,
            query,
            labels: &labels,
            filter: filter.as_ref(),
        };
        let (page, is_out_of_order) = walk.page(tips.clone(), sorting)?;
        if is_out_of_order && !matches!(sorting, Sorting::DateOrder) {
            return Ok(walk.page(tips, Sorting::DateOrder)?.0);
        }
        Ok(page)
    }
}

struct Walk<'a> {
    repo: &'a gix::Repository,
    query: &'a LogQuery,
    labels: &'a HashMap<gix::ObjectId, Vec<RefLabel>>,
    filter: Option<&'a Filter>,
}

impl Walk<'_> {
    fn page(&self, tips: Vec<gix::ObjectId>, sorting: Sorting) -> Result<(LogPage, bool)> {
        let query = self.query;
        let end = query.skip.saturating_add(query.limit);
        let mut layout = LaneLayout::new();
        let mut rows: Vec<GraphRow> = Vec::new();
        let mut index = 0;
        let mut has_more = false;
        let walk = self.repo.rev_walk(tips).sorting(sorting).all()?;
        for info in walk {
            let info = info?;
            let commit = match self.filter {
                Some(filter) => {
                    let commit = info.object()?;
                    if !filter.matches(self.repo, &commit)? {
                        continue;
                    }
                    Some(commit)
                }
                None => None,
            };
            if index == end {
                has_more = true;
            }
            let (placement, previous_edges) = if self.filter.is_some() {
                linear_placement(index)
            } else {
                let parents: Vec<gix::ObjectId> = info.parent_ids.iter().copied().collect();
                layout.place(&info.id, &parents)
            };
            if let Some(edges) = previous_edges
                && index > query.skip
                && let Some(row) = rows.last_mut()
            {
                row.edges = edges;
            }
            if has_more {
                break;
            }
            if index >= query.skip {
                let commit = match commit {
                    Some(commit) => commit,
                    None => info.object()?,
                };
                let id = commit.id;
                rows.push(GraphRow {
                    commit: summarize(&commit)?,
                    refs: self.labels.get(&id).cloned().unwrap_or_default(),
                    column: placement.column,
                    colour: placement.colour,
                    edges: Vec::new(),
                });
            }
            index += 1;
        }
        if !has_more && self.filter.is_none() && index > query.skip {
            let edges = layout.finish();
            if let Some(row) = rows.last_mut() {
                row.edges = edges;
            }
        }
        Ok((LogPage { rows, has_more }, layout.is_out_of_order()))
    }
}

fn linear_placement(index: usize) -> (Placement, Option<Vec<GraphEdge>>) {
    let placement = Placement {
        column: 0,
        colour: 0,
    };
    let edges = (index > 0).then(|| {
        vec![GraphEdge {
            from_column: 0,
            to_column: 0,
            colour: 0,
            kind: EdgeKind::Straight,
        }]
    });
    (placement, edges)
}

fn start_tips(repo: &gix::Repository, query: &LogQuery) -> Result<Vec<gix::ObjectId>> {
    let mut seen = HashSet::new();
    let mut tips = Vec::new();
    if query.start.is_empty() {
        let platform = repo.references()?;
        for reference in platform.all()? {
            let mut reference = reference?;
            let included = matches!(
                reference.name().category(),
                Some(Category::LocalBranch | Category::RemoteBranch | Category::Tag)
            );
            if !included {
                continue;
            }
            if let Ok(commit) = reference.peel_to_commit()
                && seen.insert(commit.id)
            {
                tips.push(commit.id);
            }
        }
        if let Ok(commit) = repo.head_commit()
            && seen.insert(commit.id)
        {
            tips.push(commit.id);
        }
    } else {
        for revision in &query.start {
            let spec = format!("{revision}^{{commit}}");
            let id = repo
                .rev_parse_single(spec.as_str())
                .map_err(|_| Error::InvalidRevision {
                    revision: revision.clone(),
                })?
                .detach();
            if seen.insert(id) {
                tips.push(id);
            }
        }
    }
    Ok(tips)
}

fn ref_labels(repo: &gix::Repository) -> Result<HashMap<gix::ObjectId, Vec<RefLabel>>> {
    let mut labels: HashMap<gix::ObjectId, Vec<RefLabel>> = HashMap::new();
    let head = repo.head()?;
    let head_ref = head.referent_name().map(|name| lossy(name.as_bstr()));
    if head.is_detached()
        && let Some(id) = head.id()
    {
        labels.entry(id.detach()).or_default().push(RefLabel {
            name: "HEAD".to_owned(),
            kind: RefKind::Head,
            is_head: true,
        });
    }
    let platform = repo.references()?;
    for reference in platform.all()? {
        let mut reference = reference?;
        if reference.target().try_name().is_some() {
            continue;
        }
        let kind = match reference.name().category() {
            Some(Category::LocalBranch) => RefKind::LocalBranch,
            Some(Category::RemoteBranch) => RefKind::RemoteBranch,
            Some(Category::Tag) => RefKind::Tag,
            _ => continue,
        };
        let full_name = lossy(reference.name().as_bstr());
        let name = lossy(reference.name().shorten());
        let Ok(id) = reference.peel_to_id() else {
            continue;
        };
        labels.entry(id.detach()).or_default().push(RefLabel {
            name,
            kind,
            is_head: head_ref.as_deref() == Some(full_name.as_str()),
        });
    }
    Ok(labels)
}

pub(crate) fn summarize(commit: &gix::Commit<'_>) -> Result<CommitSummary> {
    let id = CommitId::from_object_id(commit.id);
    let author = commit.author()?;
    let message = commit.message()?;
    Ok(CommitSummary {
        short_id: id.short().to_owned(),
        id,
        parents: commit
            .parent_ids()
            .map(|parent| CommitId::from_object_id(parent.detach()))
            .collect(),
        author_name: lossy(author.trim().name),
        author_email: lossy(author.trim().email),
        author_time: Timestamp::from_signature(&author),
        subject: lossy(message.summary().as_ref()),
    })
}

fn matches_search(commit: &gix::Commit<'_>, search: &str) -> Result<bool> {
    if commit.id.to_string().starts_with(search) {
        return Ok(true);
    }
    let author = commit.author()?;
    let haystacks = [
        lossy(commit.message_raw()?),
        lossy(author.name),
        lossy(author.email),
    ];
    Ok(haystacks
        .iter()
        .any(|haystack| haystack.to_lowercase().contains(search)))
}

fn touches_path(repo: &gix::Repository, commit: &gix::Commit<'_>, path: &str) -> Result<bool> {
    let own = entry_at(commit, path)?;
    let mut has_parents = false;
    for parent in commit.parent_ids() {
        has_parents = true;
        let parent = repo.find_commit(parent.detach())?;
        if entry_at(&parent, path)? == own {
            return Ok(false);
        }
    }
    Ok(has_parents || own.is_some())
}

fn entry_at(commit: &gix::Commit<'_>, path: &str) -> Result<Option<gix::ObjectId>> {
    let tree = commit.tree()?;
    Ok(tree
        .lookup_entry_by_path(path)?
        .map(|entry| entry.object_id()))
}
