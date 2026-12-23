use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ahead_behind::AheadBehind;
use crate::ref_names::short_ref_name;
use crate::text::lossy;
use crate::{CommitId, Error, Repository, Result};

const BRANCH_STATE_FILES: [&str; 4] = [
    "rebase-merge/head-name",
    "rebase-merge/update-refs",
    "rebase-apply/head-name",
    "BISECT_START",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub full_ref: String,
    pub is_local: bool,
    pub is_head: bool,
    pub target: CommitId,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub worktree_path: Option<PathBuf>,
    pub committed_at: i64,
}

struct Upstream {
    name: String,
    counts: AheadBehind,
}

impl Repository {
    pub fn branches(&self) -> Result<Vec<Branch>> {
        let repo = self.fresh_gix()?;
        let mut history = repo.clone();
        let head_ref = repo.head_name()?.map(|name| lossy(name.as_bstr()));
        let mut checked_out = checked_out_branches(&repo)?;
        let platform = repo.references()?;
        let mut branches = Vec::new();
        for mut reference in platform.local_branches()?.flatten() {
            let full_ref = lossy(reference.name().as_bstr());
            let Ok(target) = reference.peel_to_id().map(gix::Id::detach) else {
                continue;
            };
            let upstream = self.upstream(&mut history, reference.name(), target);
            let counts = upstream
                .as_ref()
                .map_or_else(AheadBehind::default, |upstream| upstream.counts);
            branches.push(Branch {
                name: lossy(reference.name().shorten()),
                is_head: head_ref.as_deref() == Some(full_ref.as_str()),
                worktree_path: checked_out.remove(&full_ref),
                committed_at: committed_at(&repo, target),
                full_ref,
                is_local: true,
                target: CommitId::from_object_id(target),
                ahead: counts.ahead,
                behind: counts.behind,
                upstream: upstream.map(|upstream| upstream.name),
            });
        }
        for mut reference in platform.remote_branches()?.flatten() {
            if reference.target().try_name().is_some() {
                continue;
            }
            let Ok(target) = reference.peel_to_id().map(gix::Id::detach) else {
                continue;
            };
            branches.push(Branch {
                name: lossy(reference.name().shorten()),
                full_ref: lossy(reference.name().as_bstr()),
                is_local: false,
                is_head: false,
                target: CommitId::from_object_id(target),
                upstream: None,
                ahead: 0,
                behind: 0,
                worktree_path: None,
                committed_at: committed_at(&repo, target),
            });
        }
        Ok(branches)
    }

    pub fn default_branch(&self) -> Result<Option<String>> {
        let repo = self.gix();
        if let Some(reference) = repo.try_find_reference("refs/remotes/origin/HEAD")?
            && let Some(target) = reference.target().try_name()
        {
            let target = lossy(target.as_bstr());
            if let Some(branch) = target.strip_prefix("refs/remotes/origin/") {
                let local = format!("refs/heads/{branch}");
                if repo.try_find_reference(local.as_str())?.is_some() {
                    return Ok(Some(branch.to_owned()));
                }
                return Ok(Some(format!("origin/{branch}")));
            }
        }
        for candidate in ["main", "master"] {
            let full_ref = format!("refs/heads/{candidate}");
            if repo.try_find_reference(full_ref.as_str())?.is_some() {
                return Ok(Some(candidate.to_owned()));
            }
        }
        let main = repo.main_repo()?;
        Ok(main.head_name()?.and_then(|name| {
            let full_ref = lossy(name.as_bstr());
            full_ref.strip_prefix("refs/heads/").map(str::to_owned)
        }))
    }

    fn upstream(
        &self,
        repo: &mut gix::Repository,
        name: &gix::refs::FullNameRef,
        target: gix::ObjectId,
    ) -> Option<Upstream> {
        let tracking = repo
            .branch_remote_tracking_ref_name(name, gix::remote::Direction::Fetch)?
            .ok()?;
        let name = lossy(tracking.as_ref().shorten());
        let tip = repo
            .try_find_reference(tracking.as_ref())
            .ok()
            .flatten()
            .and_then(|mut reference| reference.peel_to_id().map(gix::Id::detach).ok());
        let counts = tip
            .and_then(|tip| self.ahead_behind().count(repo, target, tip).ok())
            .unwrap_or_default();
        Some(Upstream { name, counts })
    }

    pub(crate) fn expect_unused_branch(&self, full_ref: &str) -> Result<()> {
        let repo = self.fresh_gix()?;
        let in_use = |path: PathBuf| Error::BranchInUse {
            branch: short_ref_name(full_ref).to_owned(),
            path,
        };
        if let Some(path) = checked_out_branches(&repo)?.remove(full_ref) {
            return Err(in_use(path));
        }
        let main = repo.main_repo()?;
        let main_dir = main.workdir().unwrap_or_else(|| main.git_dir());
        if works_on_branch(repo.common_dir(), full_ref) {
            return Err(in_use(main_dir.to_path_buf()));
        }
        for proxy in repo.worktrees()? {
            if works_on_branch(proxy.git_dir(), full_ref) {
                let path = proxy.base();
                return Err(in_use(path.unwrap_or_else(|_| proxy.git_dir().to_owned())));
            }
        }
        Ok(())
    }
}

fn works_on_branch(git_dir: &Path, full_ref: &str) -> bool {
    BRANCH_STATE_FILES.iter().any(|file| {
        std::fs::read_to_string(git_dir.join(file)).is_ok_and(|content| {
            content
                .lines()
                .any(|line| line == full_ref || line == short_ref_name(full_ref))
        })
    })
}

fn committed_at(repo: &gix::Repository, target: gix::ObjectId) -> i64 {
    repo.find_commit(target)
        .ok()
        .and_then(|commit| commit.time().ok())
        .map_or(0, |time| time.seconds)
}

fn checked_out_branches(repo: &gix::Repository) -> Result<HashMap<String, PathBuf>> {
    let mut checked_out = HashMap::new();
    let main = repo.main_repo()?;
    if let Some(work_dir) = main.workdir()
        && let Some(name) = main.head_name()?
    {
        checked_out.insert(lossy(name.as_bstr()), work_dir.to_path_buf());
    }
    for proxy in repo.worktrees()? {
        let Ok(base) = proxy.base() else {
            continue;
        };
        let Ok(worktree) = proxy.into_repo_with_possibly_inaccessible_worktree() else {
            continue;
        };
        if let Ok(Some(name)) = worktree.head_name() {
            checked_out.insert(lossy(name.as_bstr()), base);
        }
    }
    Ok(checked_out)
}
