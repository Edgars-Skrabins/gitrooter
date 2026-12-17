use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use gitrooter_git::{Worktree, WorktreeState};
use gitrooter_watch::{ChangeSet, RepositoryWatcher};

const GIT_FILE: &str = ".git";
const GIT_DIR_PREFIX: &str = "gitdir:";

pub fn canonical(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn worktree_git_dir(worktree: &Worktree, common_dir: &Path) -> Option<PathBuf> {
    if worktree.is_bare || worktree.state != WorktreeState::Ok {
        return None;
    }
    if worktree.is_main {
        return Some(common_dir.to_path_buf());
    }
    let content = std::fs::read_to_string(worktree.path.join(GIT_FILE)).ok()?;
    let target = content
        .lines()
        .find_map(|line| line.strip_prefix(GIT_DIR_PREFIX))?
        .trim();
    let target = Path::new(target);
    Some(if target.is_relative() {
        worktree.path.join(target)
    } else {
        target.to_path_buf()
    })
}

pub fn watched_worktrees(worktrees: &[Worktree], common_dir: &Path) -> BTreeMap<PathBuf, PathBuf> {
    worktrees
        .iter()
        .filter_map(|worktree| {
            let git_dir = worktree_git_dir(worktree, common_dir)?;
            Some((canonical(&worktree.path), canonical(&git_dir)))
        })
        .collect()
}

pub fn watch_plan(
    current: &BTreeSet<PathBuf>,
    wanted: &BTreeMap<PathBuf, PathBuf>,
) -> (Vec<PathBuf>, Vec<(PathBuf, PathBuf)>) {
    let removed = current
        .iter()
        .filter(|path| !wanted.contains_key(*path))
        .cloned()
        .collect();
    let added = wanted
        .iter()
        .filter(|(path, _)| !current.contains(*path))
        .map(|(path, git_dir)| (path.clone(), git_dir.clone()))
        .collect();
    (removed, added)
}

#[derive(Debug, Clone, Default)]
pub struct WatchGenerations(Arc<AtomicU64>);

impl WatchGenerations {
    pub fn next(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn is_current(&self, generation: u64) -> bool {
        self.0.load(Ordering::SeqCst) == generation
    }
}

pub struct Watching {
    watcher: RepositoryWatcher,
    worktrees: BTreeSet<PathBuf>,
}

impl Watching {
    pub fn start(
        common_dir: &Path,
        current: Option<(PathBuf, PathBuf)>,
        on_change: impl Fn(ChangeSet) + Send + 'static,
    ) -> gitrooter_watch::Result<Watching> {
        let mut watcher = RepositoryWatcher::new(on_change)?;
        watcher.watch_repository(common_dir)?;
        let mut watching = Watching {
            watcher,
            worktrees: BTreeSet::new(),
        };
        if let Some((work_dir, git_dir)) = current {
            watching.add(work_dir, &git_dir);
        }
        Ok(watching)
    }

    pub fn sync(&mut self, wanted: &BTreeMap<PathBuf, PathBuf>) -> usize {
        let (removed, added) = watch_plan(&self.worktrees, wanted);
        for path in removed {
            if let Err(error) = self.watcher.unwatch_worktree(&path) {
                tracing::debug!(%error, path = %path.display(), "could not stop watching a worktree");
            }
            self.worktrees.remove(&path);
        }
        for (work_dir, git_dir) in added {
            self.add(work_dir, &git_dir);
        }
        self.worktrees.len()
    }

    fn add(&mut self, work_dir: PathBuf, git_dir: &Path) {
        match self.watcher.watch_worktree(&work_dir, git_dir) {
            Ok(()) => {
                self.worktrees.insert(work_dir);
            }
            Err(error) => {
                tracing::warn!(%error, path = %work_dir.display(), "could not watch a worktree");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use gitrooter_git::Head;
    use tempfile::TempDir;

    use super::*;

    fn worktree(path: &Path, is_main: bool) -> Worktree {
        Worktree {
            path: path.to_path_buf(),
            is_main,
            is_current: false,
            head: Head::Branch("main".to_owned()),
            head_commit: None,
            is_bare: false,
            is_locked: false,
            lock_reason: None,
            is_prunable: false,
            prunable_reason: None,
            state: WorktreeState::Ok,
            last_modified: None,
        }
    }

    #[test]
    fn the_main_worktree_uses_the_common_dir() {
        let common = Path::new("repo/.git");
        assert_eq!(
            worktree_git_dir(&worktree(Path::new("repo"), true), common),
            Some(common.to_path_buf())
        );
    }

    #[test]
    fn linked_worktrees_read_their_git_file() {
        let dir = TempDir::new().unwrap();
        let absolute = dir.path().join("absolute");
        let relative = dir.path().join("relative");
        fs::create_dir_all(&absolute).unwrap();
        fs::create_dir_all(&relative).unwrap();
        let target = dir.path().join("repo/.git/worktrees/absolute");
        fs::write(
            absolute.join(".git"),
            format!("gitdir: {}\n", target.display()),
        )
        .unwrap();
        fs::write(
            relative.join(".git"),
            "gitdir: ../repo/.git/worktrees/relative\n",
        )
        .unwrap();
        let common = dir.path().join("repo/.git");
        assert_eq!(
            worktree_git_dir(&worktree(&absolute, false), &common),
            Some(target)
        );
        assert_eq!(
            worktree_git_dir(&worktree(&relative, false), &common),
            Some(relative.join("../repo/.git/worktrees/relative"))
        );
    }

    #[test]
    fn missing_and_bare_worktrees_are_not_watched() {
        let dir = TempDir::new().unwrap();
        let common = dir.path().join(".git");
        let mut missing = worktree(&dir.path().join("gone"), false);
        missing.state = WorktreeState::Missing;
        assert_eq!(worktree_git_dir(&missing, &common), None);
        let mut bare = worktree(dir.path(), true);
        bare.is_bare = true;
        assert_eq!(worktree_git_dir(&bare, &common), None);
        assert_eq!(
            worktree_git_dir(&worktree(&dir.path().join("no-git-file"), false), &common),
            None
        );
    }

    #[test]
    fn only_the_latest_sync_is_current() {
        let generations = WatchGenerations::default();
        let first = generations.next();
        let shared = generations.clone();
        let second = shared.next();
        assert!(!generations.is_current(first));
        assert!(generations.is_current(second));
        assert!(shared.is_current(second));
    }

    #[test]
    fn plans_only_the_differences() {
        let current: BTreeSet<PathBuf> = ["a", "b"].into_iter().map(PathBuf::from).collect();
        let wanted: BTreeMap<PathBuf, PathBuf> = [("b", "gb"), ("c", "gc")]
            .into_iter()
            .map(|(path, git)| (PathBuf::from(path), PathBuf::from(git)))
            .collect();
        let (removed, added) = watch_plan(&current, &wanted);
        assert_eq!(removed, [PathBuf::from("a")]);
        assert_eq!(added, [(PathBuf::from("c"), PathBuf::from("gc"))]);
        let (removed, added) = watch_plan(&wanted.keys().cloned().collect(), &wanted);
        assert!(removed.is_empty() && added.is_empty());
    }
}
