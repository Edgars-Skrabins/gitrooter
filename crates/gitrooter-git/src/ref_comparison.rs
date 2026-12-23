use gix::ObjectId;
use gix::revision::walk::Sorting;
use gix::traverse::commit::simple::CommitTimeOrder;

use crate::log::summarize;
use crate::ref_names::check_revision;
use crate::{CommitSummary, Error, Repository, Result};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RefComparison {
    pub ahead: usize,
    pub behind: usize,
    pub commits: Vec<CommitSummary>,
}

impl Repository {
    pub fn compare_refs(
        &self,
        head: &str,
        base: Option<&str>,
        limit: usize,
    ) -> Result<RefComparison> {
        let mut repo = self.fresh_gix()?;
        let head = resolve_commit(&repo, head)?;
        let base = base.map(|base| resolve_commit(&repo, base)).transpose()?;
        let counts = match base {
            Some(base) => self.ahead_behind().count(&mut repo, head, base)?,
            None => Default::default(),
        };
        let walk = repo
            .rev_walk([head])
            .with_hidden(base)
            .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
            .all()?;
        let mut commits = Vec::new();
        for info in walk.take(limit) {
            commits.push(summarize(&info?.object()?)?);
        }
        Ok(RefComparison {
            ahead: counts.ahead,
            behind: counts.behind,
            commits,
        })
    }
}

fn resolve_commit(repo: &gix::Repository, revision: &str) -> Result<ObjectId> {
    let spec = format!("{}^{{commit}}", check_revision(revision)?);
    repo.rev_parse_single(spec.as_str())
        .map(gix::Id::detach)
        .map_err(|_| Error::InvalidRevision {
            revision: revision.to_owned(),
        })
}
