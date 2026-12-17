use std::path::Path;

use gix::revision::walk::Sorting;
use gix::traverse::commit::simple::CommitTimeOrder;

use crate::log::summarize;
use crate::{CommitSummary, Error, Repository, Result};

impl Repository {
    pub fn worktree_commits(
        &self,
        path: &Path,
        base_branch: &str,
        limit: usize,
    ) -> Result<Vec<CommitSummary>> {
        let worktree = self.open_worktree(path)?;
        let repo = worktree.gix();
        let Some(head) = repo.head()?.id() else {
            return Ok(Vec::new());
        };
        let spec = format!("{base_branch}^{{commit}}");
        let base = repo
            .rev_parse_single(spec.as_str())
            .map_err(|_| Error::InvalidRevision {
                revision: base_branch.to_owned(),
            })?
            .detach();
        let walk = repo
            .rev_walk([head.detach()])
            .with_hidden([base])
            .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
            .all()?;
        let mut commits = Vec::new();
        for info in walk.take(limit) {
            commits.push(summarize(&info?.object()?)?);
        }
        Ok(commits)
    }
}
