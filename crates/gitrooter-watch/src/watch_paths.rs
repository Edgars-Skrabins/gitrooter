use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use notify::EventKind;
use notify::event::{CreateKind, ModifyKind};
use notify_debouncer_full::DebouncedEvent;

use crate::ChangeSet;
use crate::change_set::insert_path;
use crate::ignore_rules::{GITIGNORE, IgnoreRules, contains_gitignore};

const WORKTREES: &str = "worktrees";
const IGNORED_GIT_FOLDERS: [&str; 2] = ["objects", "logs"];
const REF_FILES: [&str; 5] = [
    "packed-refs",
    "HEAD",
    "FETCH_HEAD",
    "config",
    "config.worktree",
];
const OPERATION_ENTRIES: [&str; 7] = [
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "BISECT_LOG",
    "rebase-merge",
    "rebase-apply",
    "sequencer",
];

#[derive(Debug, Clone)]
pub(crate) struct WatchedWorktree {
    requested: PathBuf,
    work_dir: PathBuf,
    git_dir: PathBuf,
    rules: IgnoreRules,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct WatchPaths {
    common_dir: Option<PathBuf>,
    worktrees: Vec<WatchedWorktree>,
}

impl WatchPaths {
    pub(crate) fn set_common_dir(&mut self, common_dir: PathBuf) {
        self.common_dir = Some(common_dir);
    }

    pub(crate) fn add_worktree(&mut self, requested: &Path, work_dir: PathBuf, git_dir: PathBuf) {
        let rules = IgnoreRules::load(&work_dir, &self.exclude_files(&git_dir));
        self.worktrees
            .retain(|worktree| worktree.work_dir != work_dir);
        self.worktrees.push(WatchedWorktree {
            requested: requested.to_path_buf(),
            work_dir,
            git_dir,
            rules,
        });
    }

    pub(crate) fn remove_worktree(&mut self, work_dir: &Path) -> bool {
        let canonical = dunce::canonicalize(work_dir).ok();
        let before = self.worktrees.len();
        self.worktrees.retain(|worktree| {
            worktree.requested != work_dir
                && worktree.work_dir != work_dir
                && canonical.as_ref() != Some(&worktree.work_dir)
        });
        self.worktrees.len() != before
    }

    pub(crate) fn roots(&self) -> Vec<PathBuf> {
        let mut desired: Vec<&Path> = self
            .common_dir
            .iter()
            .map(PathBuf::as_path)
            .chain(
                self.worktrees
                    .iter()
                    .flat_map(|worktree| [worktree.work_dir.as_path(), worktree.git_dir.as_path()]),
            )
            .collect();
        desired.sort();
        desired.dedup();
        let mut roots: Vec<PathBuf> = Vec::new();
        for path in desired {
            if !roots.iter().any(|root| path.starts_with(root)) {
                roots.push(path.to_path_buf());
            }
        }
        roots
    }

    pub(crate) fn everything(&self) -> ChangeSet {
        let work_dirs: Vec<PathBuf> = self
            .worktrees
            .iter()
            .map(|worktree| worktree.requested.clone())
            .collect();
        ChangeSet {
            refs_changed: true,
            worktrees_changed: true,
            index_changed: work_dirs.clone(),
            files_changed: work_dirs.clone(),
            operation_changed: work_dirs,
        }
    }

    pub(crate) fn classify(&mut self, events: &[DebouncedEvent]) -> ChangeSet {
        if events.iter().any(|event| event.need_rescan()) {
            return self.everything();
        }
        let events = events
            .iter()
            .filter(|event| !matches!(event.kind, EventKind::Access(_)));
        let paths: Vec<&Path> = events
            .clone()
            .flat_map(|event| event.paths.iter().map(PathBuf::as_path))
            .collect();
        let rule_paths: Vec<&Path> = events
            .flat_map(|event| event.paths.iter().map(|path| (&event.kind, path.as_path())))
            .filter(|(kind, path)| self.brings_rules(kind, path))
            .map(|(_, path)| path)
            .collect();
        self.reload_rules(&rule_paths);
        let mut changes = ChangeSet::default();
        for path in paths {
            self.classify_path(path, &mut changes);
        }
        changes
    }

    fn brings_rules(&self, kind: &EventKind, path: &Path) -> bool {
        if path.file_name() == Some(OsStr::new(GITIGNORE)) {
            return true;
        }
        let is_ignored = || {
            self.worktree_containing(path)
                .is_none_or(|worktree| worktree.rules.is_ignored(path, true))
        };
        match kind {
            EventKind::Create(CreateKind::Folder) => path.join(GITIGNORE).is_file(),
            EventKind::Modify(ModifyKind::Name(_)) => {
                path.is_dir() && !is_ignored() && contains_gitignore(path)
            }
            _ => false,
        }
    }

    fn reload_rules(&mut self, paths: &[&Path]) {
        let mut stale: Vec<PathBuf> = Vec::new();
        for path in paths {
            if self.git_dir_containing(path).is_none()
                && let Some(worktree) = self.worktree_containing(path)
            {
                insert_path(&mut stale, &worktree.work_dir);
            }
        }
        for work_dir in stale {
            let Some(index) = self
                .worktrees
                .iter()
                .position(|worktree| worktree.work_dir == work_dir)
            else {
                continue;
            };
            let exclude_files = self.exclude_files(&self.worktrees[index].git_dir);
            self.worktrees[index].rules = IgnoreRules::load(&work_dir, &exclude_files);
        }
    }

    fn classify_path(&self, path: &Path, changes: &mut ChangeSet) {
        if let Some((git_dir, owner)) = self.git_dir_containing(path) {
            self.classify_git_path(git_dir, owner, path, changes);
        } else if let Some(worktree) = self.worktree_containing(path) {
            worktree.classify_file(path, changes);
        }
    }

    fn classify_git_path(
        &self,
        git_dir: &Path,
        owner: Option<&WatchedWorktree>,
        path: &Path,
        changes: &mut ChangeSet,
    ) {
        let Ok(relative) = path.strip_prefix(git_dir) else {
            return;
        };
        if self.common_dir.as_deref() == Some(git_dir) && relative.starts_with(WORKTREES) {
            let entry: PathBuf = relative.components().skip(2).collect();
            if !is_ignored_git_path(&entry) {
                changes.worktrees_changed = true;
                classify_git_entry(&entry, None, changes);
            }
            return;
        }
        if is_ignored_git_path(relative) {
            return;
        }
        if is_linked_git_dir(git_dir) {
            changes.worktrees_changed = true;
        }
        classify_git_entry(relative, owner, changes);
    }

    fn git_dir_containing(&self, path: &Path) -> Option<(&Path, Option<&WatchedWorktree>)> {
        let common = self.common_dir.as_deref().map(|common_dir| {
            let owner = self
                .worktrees
                .iter()
                .find(|worktree| worktree.git_dir == common_dir);
            (common_dir, owner)
        });
        let linked = self
            .worktrees
            .iter()
            .map(|worktree| (worktree.git_dir.as_path(), Some(worktree)));
        common
            .into_iter()
            .chain(linked)
            .filter(|(git_dir, _)| path.starts_with(git_dir))
            .max_by_key(|(git_dir, _)| git_dir.components().count())
    }

    fn worktree_containing(&self, path: &Path) -> Option<&WatchedWorktree> {
        self.worktrees
            .iter()
            .filter(|worktree| path.starts_with(&worktree.work_dir))
            .max_by_key(|worktree| worktree.work_dir.components().count())
    }

    fn exclude_files(&self, git_dir: &Path) -> Vec<PathBuf> {
        let mut files = vec![git_dir.join("info").join("exclude")];
        if let Some(common_dir) = &self.common_dir {
            insert_path(&mut files, &common_dir.join("info").join("exclude"));
        }
        files
    }
}

impl WatchedWorktree {
    fn classify_file(&self, path: &Path, changes: &mut ChangeSet) {
        let Ok(relative) = path.strip_prefix(&self.work_dir) else {
            return;
        };
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|component| component.as_os_str() == ".git")
        {
            return;
        }
        if self.rules.is_ignored(path, path.is_dir()) {
            return;
        }
        insert_path(&mut changes.files_changed, &self.requested);
    }
}

fn is_ignored_git_path(relative: &Path) -> bool {
    let mut components = relative.components();
    let Some(first) = components.next() else {
        return false;
    };
    IGNORED_GIT_FOLDERS.contains(&first.as_os_str().to_string_lossy().as_ref())
        || relative
            .components()
            .any(|component| component.as_os_str().to_string_lossy().ends_with(".lock"))
}

fn is_linked_git_dir(git_dir: &Path) -> bool {
    git_dir
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|name| name == WORKTREES)
}

fn classify_git_entry(entry: &Path, owner: Option<&WatchedWorktree>, changes: &mut ChangeSet) {
    let Some(first) = entry.components().next() else {
        return;
    };
    let first = first.as_os_str().to_string_lossy();
    let is_single = entry.components().count() == 1;
    if first == "refs" || (is_single && REF_FILES.contains(&first.as_ref())) {
        changes.refs_changed = true;
    } else if is_single && first == "index" {
        if let Some(owner) = owner {
            insert_path(&mut changes.index_changed, &owner.requested);
        }
    } else if OPERATION_ENTRIES.contains(&first.as_ref())
        && let Some(owner) = owner
    {
        insert_path(&mut changes.operation_changed, &owner.requested);
    }
}

#[cfg(test)]
mod tests {
    use notify::Event;
    use notify::event::{Flag, RenameMode};
    use tempfile::TempDir;

    use super::*;

    struct Layout {
        _dir: TempDir,
        main: PathBuf,
        common: PathBuf,
        linked: PathBuf,
        linked_git: PathBuf,
        paths: WatchPaths,
    }

    fn layout() -> Layout {
        let dir = TempDir::new().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let main = root.join("main");
        let common = main.join(".git");
        let linked = root.join("linked");
        let linked_git = common.join("worktrees").join("linked");
        for path in [&common, &linked, &linked_git] {
            std::fs::create_dir_all(path).unwrap();
        }
        std::fs::write(main.join(".gitignore"), "target/\n*.tmp\n").unwrap();
        let mut paths = WatchPaths::default();
        paths.set_common_dir(common.clone());
        paths.add_worktree(&main, main.clone(), common.clone());
        paths.add_worktree(&linked, linked.clone(), linked_git.clone());
        Layout {
            _dir: dir,
            main,
            common,
            linked,
            linked_git,
            paths,
        }
    }

    fn event(paths: &[&Path]) -> DebouncedEvent {
        let mut event = Event::new(EventKind::Modify(ModifyKind::Any));
        for path in paths {
            event = event.add_path(path.to_path_buf());
        }
        DebouncedEvent::new(event, std::time::Instant::now())
    }

    fn classify(layout: &mut Layout, paths: &[&Path]) -> ChangeSet {
        layout.paths.classify(&[event(paths)])
    }

    #[test]
    fn deduplicates_nested_roots() {
        let layout = layout();
        assert_eq!(
            layout.paths.roots(),
            vec![layout.linked.clone(), layout.main.clone()]
        );
    }

    #[test]
    fn maps_main_git_dir_entries() {
        let mut layout = layout();
        let common = layout.common.clone();
        let refs = classify(&mut layout, &[&common.join("refs/heads/main")]);
        assert_eq!(
            refs,
            ChangeSet {
                refs_changed: true,
                ..ChangeSet::default()
            }
        );
        for name in ["HEAD", "packed-refs", "FETCH_HEAD"] {
            assert!(classify(&mut layout, &[&common.join(name)]).refs_changed);
        }
        let index = classify(&mut layout, &[&common.join("index")]);
        assert_eq!(index.index_changed, vec![layout.main.clone()]);
        assert!(!index.refs_changed);
        let operation = classify(
            &mut layout,
            &[
                &common.join("MERGE_HEAD"),
                &common.join("rebase-merge/done"),
            ],
        );
        assert_eq!(operation.operation_changed, vec![layout.main.clone()]);
    }

    #[test]
    fn ignores_objects_logs_and_lock_files() {
        let mut layout = layout();
        let common = layout.common.clone();
        let linked_git = layout.linked_git.clone();
        let changes = classify(
            &mut layout,
            &[
                &common.join("objects/ab/cdef"),
                &common.join("logs/HEAD"),
                &common.join("index.lock"),
                &common.join("refs/heads/main.lock"),
                &common.join("config.lock"),
                &linked_git.join("logs/HEAD"),
                &linked_git.join("HEAD.lock"),
            ],
        );
        assert!(changes.is_empty(), "{changes:?}");
    }

    #[test]
    fn configuration_changes_count_as_ref_changes() {
        let mut layout = layout();
        let common = layout.common.clone();
        let linked_git = layout.linked_git.clone();
        assert!(classify(&mut layout, &[&common.join("config")]).refs_changed);
        assert!(classify(&mut layout, &[&common.join("config.worktree")]).refs_changed);
        assert!(classify(&mut layout, &[&linked_git.join("config.worktree")]).refs_changed);
    }

    #[test]
    fn maps_linked_git_dir_entries_to_their_worktree() {
        let mut layout = layout();
        let linked_git = layout.linked_git.clone();
        let head = classify(&mut layout, &[&linked_git.join("HEAD")]);
        assert!(head.refs_changed);
        assert!(head.worktrees_changed);
        let index = classify(&mut layout, &[&linked_git.join("index")]);
        assert!(index.worktrees_changed);
        assert_eq!(index.index_changed, vec![layout.linked.clone()]);
        let operation = classify(&mut layout, &[&linked_git.join("CHERRY_PICK_HEAD")]);
        assert_eq!(operation.operation_changed, vec![layout.linked.clone()]);
    }

    #[test]
    fn reports_unregistered_worktrees_as_worktree_changes() {
        let mut layout = layout();
        let other = layout.common.join("worktrees/other");
        let created = classify(&mut layout, &[&other]);
        assert_eq!(
            created,
            ChangeSet {
                worktrees_changed: true,
                ..ChangeSet::default()
            }
        );
        let index = classify(&mut layout, &[&other.join("index")]);
        assert!(index.worktrees_changed);
        assert!(index.index_changed.is_empty());
        let logs = classify(&mut layout, &[&other.join("logs/HEAD")]);
        assert!(logs.is_empty());
    }

    #[test]
    fn maps_working_files_and_skips_ignored_ones() {
        let mut layout = layout();
        let main = layout.main.clone();
        let linked = layout.linked.clone();
        let changes = classify(
            &mut layout,
            &[&main.join("src/lib.rs"), &linked.join("notes.txt")],
        );
        assert_eq!(changes.files_changed, vec![main.clone(), linked.clone()]);
        let ignored = classify(
            &mut layout,
            &[
                &main.join("target/debug/app"),
                &main.join("scratch.tmp"),
                &main,
                &linked.join(".git"),
            ],
        );
        assert!(ignored.is_empty(), "{ignored:?}");
    }

    #[test]
    fn reloads_rules_when_a_gitignore_changes() {
        let mut layout = layout();
        let main = layout.main.clone();
        std::fs::write(main.join(".gitignore"), "*.txt\n").unwrap();
        let changes = classify(&mut layout, &[&main.join(".gitignore")]);
        assert_eq!(changes.files_changed, vec![main.clone()]);
        assert!(classify(&mut layout, &[&main.join("notes.txt")]).is_empty());
        assert!(!classify(&mut layout, &[&main.join("scratch.tmp")]).is_empty());
    }

    #[test]
    fn new_and_moved_folders_bring_their_rules() {
        for kind in [
            EventKind::Create(CreateKind::Folder),
            EventKind::Modify(ModifyKind::Name(RenameMode::To)),
        ] {
            let mut layout = layout();
            let folder = layout.main.join("sub");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(".gitignore"), "*.txt\n").unwrap();
            let arrived = Event::new(kind).add_path(folder.clone());
            let arrived = DebouncedEvent::new(arrived, std::time::Instant::now());
            layout.paths.classify(&[arrived]);
            assert!(
                classify(&mut layout, &[&folder.join("notes.txt")]).is_empty(),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn reports_everything_on_rescan() {
        let mut layout = layout();
        let rescan = Event::new(EventKind::Create(CreateKind::Any)).set_flag(Flag::Rescan);
        let changes = layout
            .paths
            .classify(&[DebouncedEvent::new(rescan, std::time::Instant::now())]);
        assert_eq!(changes, layout.paths.everything());
        assert!(changes.refs_changed && changes.worktrees_changed);
        assert_eq!(changes.files_changed.len(), 2);
    }

    #[test]
    fn removes_worktrees_by_requested_path() {
        let mut layout = layout();
        let linked = layout.linked.clone();
        assert!(layout.paths.remove_worktree(&linked));
        assert!(!layout.paths.remove_worktree(&linked));
        assert_eq!(layout.paths.roots(), vec![layout.main.clone()]);
    }
}
