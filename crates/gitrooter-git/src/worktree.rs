use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::info::read_head;
use crate::text::lossy;
use crate::{CommitId, Error, Head, Repository, Result, Timestamp};

const WORKTREES_DIR: &str = "worktrees";
const GITDIR_FILE: &str = "gitdir";
const LOCKED_FILE: &str = "locked";
const UNREADABLE_HEAD: &str = "HEAD cannot be read";
const GIT_FILE: &str = ".git";
const GIT_FILE_PREFIX: &str = "gitdir:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub is_main: bool,
    pub is_current: bool,
    pub head: Option<Head>,
    pub problem: Option<String>,
    pub head_commit: Option<HeadCommit>,
    pub is_bare: bool,
    pub is_locked: bool,
    pub lock_reason: Option<String>,
    pub is_prunable: bool,
    pub prunable_reason: Option<String>,
    pub state: WorktreeState,
    pub last_modified: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadCommit {
    pub id: CommitId,
    pub subject: String,
    pub time: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorktreeState {
    Ok,
    Missing,
    Prunable,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Entry {
    path: String,
    head: Option<String>,
    branch: Option<String>,
    is_bare: bool,
    is_locked: bool,
    lock_reason: Option<String>,
    is_prunable: bool,
    prunable_reason: Option<String>,
}

impl Repository {
    pub fn worktrees(&self) -> Result<Vec<Worktree>> {
        let repo = self.gix();
        let output = self
            .cli()
            .run(repo.common_dir(), ["worktree", "list", "--porcelain", "-z"])?;
        let current = repo
            .workdir()
            .and_then(|dir| std::fs::canonicalize(dir).ok());
        let mut commits = HashMap::new();
        Ok(parse_entries(&output)
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                build_worktree(&repo, entry, index == 0, current.as_deref(), &mut commits)
            })
            .collect())
    }

    pub fn repair_worktree(&self, new_path: &Path) -> Result<()> {
        let repo = self.gix();
        let new_path = std::path::absolute(new_path)?;
        self.cli().run(
            repo.common_dir(),
            [
                OsStr::new("worktree"),
                OsStr::new("repair"),
                new_path.as_os_str(),
            ],
        )?;
        Ok(())
    }

    pub fn relocate_worktree(&self, missing: &Path, new_path: &Path) -> Result<()> {
        let missing = normalize(missing);
        let new_path = std::path::absolute(new_path)?;
        if !self.is_missing_worktree(&missing)? {
            return Err(Error::WorktreeNotMissing { path: missing });
        }
        let admin_root = self.gix().common_dir().join(WORKTREES_DIR);
        let admin = admin_dir(&admin_root, &missing)?.ok_or_else(|| Error::WorktreeNotMissing {
            path: missing.clone(),
        })?;
        let linked = linked_admin_dir(&new_path).and_then(|dir| std::fs::canonicalize(dir).ok());
        if linked.is_none() || linked != std::fs::canonicalize(&admin).ok() {
            return Err(Error::NotTheMissingWorktree {
                missing,
                found: new_path,
            });
        }
        self.repair_worktree(&new_path)?;
        let found = std::fs::canonicalize(&new_path).ok();
        let repaired = self.worktrees()?.iter().any(|worktree| {
            worktree.state == WorktreeState::Ok
                && std::fs::canonicalize(&worktree.path).ok() == found
        });
        if !repaired || self.is_missing_worktree(&missing)? {
            return Err(Error::WorktreeStillMissing { path: missing });
        }
        Ok(())
    }

    fn is_missing_worktree(&self, path: &Path) -> Result<bool> {
        Ok(self
            .worktrees()?
            .iter()
            .any(|worktree| worktree.path == path && worktree.state != WorktreeState::Ok))
    }

    pub fn prune_worktrees(&self, dry_run: bool) -> Result<Vec<Worktree>> {
        let prunable: Vec<Worktree> = self
            .worktrees()?
            .into_iter()
            .filter(|worktree| worktree.is_prunable)
            .collect();
        if dry_run || prunable.is_empty() {
            return Ok(prunable);
        }
        self.cli()
            .run(self.gix().common_dir(), ["worktree", "prune"])?;
        let remaining = self.worktrees()?;
        Ok(prunable
            .into_iter()
            .filter(|pruned| {
                !remaining
                    .iter()
                    .any(|worktree| worktree.path == pruned.path)
            })
            .collect())
    }

    pub fn prune_worktrees_matching(&self, paths: &[PathBuf]) -> Result<Vec<Worktree>> {
        let requested: Vec<PathBuf> = paths.iter().map(|path| normalize(path)).collect();
        let admin_root = self.gix().common_dir().join(WORKTREES_DIR);
        let mut pruned = Vec::new();
        for worktree in self.worktrees()? {
            let confirmed = !worktree.is_main
                && !worktree.is_locked
                && worktree.is_prunable
                && worktree.state == WorktreeState::Missing
                && requested.contains(&worktree.path);
            if !confirmed {
                continue;
            }
            if let Some(admin) = missing_admin_dir(&admin_root, &worktree.path)? {
                std::fs::remove_dir_all(admin)?;
                pruned.push(worktree);
            }
        }
        Ok(pruned)
    }

    pub(crate) fn open_worktree(&self, path: &Path) -> Result<Repository> {
        let worktree = Repository::open_with_cli(path, self.cli().clone())?;
        let own = std::fs::canonicalize(self.gix().common_dir()).ok();
        let other = std::fs::canonicalize(worktree.gix().common_dir()).ok();
        if own.is_none() || own != other {
            return Err(Error::NotAWorktree {
                path: path.to_path_buf(),
            });
        }
        Ok(worktree.sharing_counts_of(self))
    }
}

pub(crate) fn head_commit(repo: &gix::Repository, id: gix::ObjectId) -> Result<HeadCommit> {
    let commit = repo.find_commit(id)?;
    let committer = commit.committer()?;
    let message = commit.message()?;
    Ok(HeadCommit {
        id: CommitId::from_object_id(id),
        subject: lossy(message.summary().as_ref()),
        time: Timestamp::from_signature(&committer),
    })
}

fn cached_head_commit(
    repo: &gix::Repository,
    id: gix::ObjectId,
    commits: &mut HashMap<gix::ObjectId, HeadCommit>,
) -> Result<HeadCommit> {
    if let Some(commit) = commits.get(&id) {
        return Ok(commit.clone());
    }
    let commit = head_commit(repo, id)?;
    commits.insert(id, commit.clone());
    Ok(commit)
}

fn normalize(path: &Path) -> PathBuf {
    path.components().collect()
}

fn missing_admin_dir(admin_root: &Path, worktree: &Path) -> Result<Option<PathBuf>> {
    let Some(admin) = admin_dir(admin_root, worktree)? else {
        return Ok(None);
    };
    let is_gone = !admin.join(LOCKED_FILE).exists() && !worktree.exists();
    Ok(is_gone.then_some(admin))
}

fn admin_dir(admin_root: &Path, worktree: &Path) -> Result<Option<PathBuf>> {
    let entries = match std::fs::read_dir(admin_root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let admin = entry?.path();
        let Ok(gitdir) = std::fs::read(admin.join(GITDIR_FILE)) else {
            continue;
        };
        let gitdir = admin.join(lossy(&gitdir).trim());
        let points_here = gitdir
            .parent()
            .is_some_and(|parent| resolve(parent) == *worktree);
        if points_here {
            return Ok(Some(admin));
        }
    }
    Ok(None)
}

fn linked_admin_dir(worktree: &Path) -> Option<PathBuf> {
    let content = std::fs::read(worktree.join(GIT_FILE)).ok()?;
    let target = lossy(&content);
    let target = target.trim().strip_prefix(GIT_FILE_PREFIX)?.trim();
    Some(worktree.join(target))
}

fn resolve(path: &Path) -> PathBuf {
    let mut resolved = PathBuf::new();
    for component in path.components() {
        if component == Component::ParentDir {
            resolved.pop();
        } else {
            resolved.push(component);
        }
    }
    resolved
}

fn is_current(path: &Path, current: Option<&Path>) -> bool {
    let Some(current) = current else {
        return false;
    };
    let same_name = match (path.file_name(), current.file_name()) {
        (Some(name), Some(current_name)) => name.eq_ignore_ascii_case(current_name),
        _ => false,
    };
    same_name && std::fs::canonicalize(path).ok().as_deref() == Some(current)
}

fn build_worktree(
    repo: &gix::Repository,
    entry: Entry,
    is_main: bool,
    current: Option<&Path>,
    commits: &mut HashMap<gix::ObjectId, HeadCommit>,
) -> Worktree {
    let path: PathBuf = Path::new(&entry.path).components().collect();
    let (head, head_id) = if entry.is_bare {
        bare_head(repo).unwrap_or_default()
    } else {
        let head_id = entry
            .head
            .as_deref()
            .and_then(|id| gix::ObjectId::from_hex(id.as_bytes()).ok())
            .filter(|id| !id.is_null());
        (entry_head(&entry, head_id), head_id)
    };
    let head_commit = head_id.and_then(|id| cached_head_commit(repo, id, commits).ok());
    let problem = match head_id {
        _ if head.is_none() => Some(UNREADABLE_HEAD.to_owned()),
        Some(id) if head_commit.is_none() => {
            let id = CommitId::from_object_id(id);
            Some(format!("Commit {} is missing", id.short()))
        }
        _ => None,
    };
    let may_be_missing = !entry.is_bare && (entry.is_prunable || entry.is_locked);
    let state = if may_be_missing && !path.is_dir() {
        WorktreeState::Missing
    } else if entry.is_prunable {
        WorktreeState::Prunable
    } else {
        WorktreeState::Ok
    };
    Worktree {
        is_current: is_current(&path, current),
        path,
        is_main,
        head,
        problem,
        last_modified: head_commit.as_ref().map(|commit| commit.time),
        head_commit,
        is_bare: entry.is_bare,
        is_locked: entry.is_locked,
        lock_reason: entry.lock_reason,
        is_prunable: entry.is_prunable,
        prunable_reason: entry.prunable_reason,
        state,
    }
}

fn bare_head(repo: &gix::Repository) -> Result<(Option<Head>, Option<gix::ObjectId>)> {
    let main = repo.main_repo()?;
    let head_id = main.head()?.id().map(|id| id.detach());
    Ok((Some(read_head(&main)?), head_id))
}

fn entry_head(entry: &Entry, head_id: Option<gix::ObjectId>) -> Option<Head> {
    match (&entry.branch, head_id) {
        (Some(branch), Some(_)) => Some(Head::Branch(short_branch(branch))),
        (Some(branch), None) => Some(Head::Unborn(short_branch(branch))),
        (None, Some(id)) => Some(Head::Detached(CommitId::from_object_id(id))),
        (None, None) => None,
    }
}

fn short_branch(full_ref: &str) -> String {
    full_ref
        .strip_prefix("refs/heads/")
        .unwrap_or(full_ref)
        .to_owned()
}

fn parse_entries(output: &[u8]) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut current: Option<Entry> = None;
    for field in output.split(|byte| *byte == 0) {
        if field.is_empty() {
            entries.extend(current.take());
            continue;
        }
        let field = lossy(field);
        let (key, value) = match field.split_once(' ') {
            Some((key, value)) => (key, Some(value)),
            None => (field.as_str(), None),
        };
        if key == "worktree" {
            entries.extend(current.take());
            current = Some(Entry {
                path: value.unwrap_or_default().to_owned(),
                ..Entry::default()
            });
            continue;
        }
        let Some(entry) = current.as_mut() else {
            continue;
        };
        let reason = value.filter(|value| !value.is_empty()).map(str::to_owned);
        match key {
            "HEAD" => entry.head = value.map(str::to_owned),
            "branch" => entry.branch = value.map(str::to_owned),
            "bare" => entry.is_bare = true,
            "locked" => {
                entry.is_locked = true;
                entry.lock_reason = reason;
            }
            "prunable" => {
                entry.is_prunable = true;
                entry.prunable_reason = reason;
            }
            _ => {}
        }
    }
    entries.extend(current);
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn parses_porcelain_records() {
        let output = format!(
            "worktree /repo\0HEAD {ID}\0branch refs/heads/main\0\0worktree /agents/one two\0HEAD {ID}\0detached\0locked agent is busy\0\0worktree /gone\0HEAD {ID}\0branch refs/heads/feature/x\0locked\0prunable gitdir file points to non-existent location\0\0"
        );
        let entries = parse_entries(output.as_bytes());
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].path, "/repo");
        assert_eq!(entries[0].branch.as_deref(), Some("refs/heads/main"));
        assert!(!entries[0].is_locked);
        assert_eq!(entries[1].path, "/agents/one two");
        assert_eq!(entries[1].branch, None);
        assert_eq!(entries[1].head.as_deref(), Some(ID));
        assert!(entries[1].is_locked);
        assert_eq!(entries[1].lock_reason.as_deref(), Some("agent is busy"));
        assert!(entries[2].is_locked);
        assert_eq!(entries[2].lock_reason, None);
        assert!(entries[2].is_prunable);
        assert_eq!(
            entries[2].prunable_reason.as_deref(),
            Some("gitdir file points to non-existent location")
        );
    }

    #[test]
    fn parses_bare_records() {
        let entries = parse_entries(b"worktree /repo.git\0bare\0\0");
        assert_eq!(entries.len(), 1);
        assert!(entries[0].is_bare);
        assert_eq!(entries[0].head, None);
    }

    #[test]
    fn resolves_heads() {
        let id = gix::ObjectId::from_hex(ID.as_bytes()).unwrap();
        let branch = Entry {
            branch: Some("refs/heads/feature/x".to_owned()),
            ..Entry::default()
        };
        assert_eq!(
            entry_head(&branch, Some(id)),
            Some(Head::Branch("feature/x".to_owned()))
        );
        assert_eq!(
            entry_head(&branch, None),
            Some(Head::Unborn("feature/x".to_owned()))
        );
        assert_eq!(
            entry_head(&Entry::default(), Some(id)),
            Some(Head::Detached(ID.parse().unwrap()))
        );
        assert_eq!(entry_head(&Entry::default(), None), None);
    }
}
