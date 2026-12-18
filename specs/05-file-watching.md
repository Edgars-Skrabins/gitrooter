# 05 — File watching and live refresh

Crate: `gitrooter-watch`

## Goal

Tell the app, quickly and cheaply, when anything relevant changes in a repository or any of its worktrees, so status, worktree list and diffs refresh by themselves while agents work.

## API

```rust
pub struct RepositoryWatcher;
impl RepositoryWatcher {
    pub fn new(on_change: impl Fn(ChangeSet) + Send + 'static) -> Result<Self>;
    pub fn watch_repository(&mut self, common_dir: &Path) -> Result<()>;
    pub fn watch_worktree(&mut self, work_dir: &Path, git_dir: &Path) -> Result<()>;
    pub fn unwatch_worktree(&mut self, work_dir: &Path) -> Result<()>;
}
```

The crate takes paths; it does not know about Git beyond the folder names it filters.

## ChangeSet

Debounced batch of what changed:
- `refs_changed` (anything under `refs/`, `packed-refs`, `HEAD`, `FETCH_HEAD`)
- `worktrees_changed` (anything under the common dir's `worktrees/` folder: a worktree added, removed or switched branch)
- `index_changed: Vec<work_dir>` (a worktree's `index`)
- `files_changed: Vec<work_dir>` (working files inside a worktree)
- `operation_changed: Vec<work_dir>` (`MERGE_HEAD`, `rebase-merge/` etc.)

## Behaviour

- Built on `notify` with `notify-debouncer-full`; 300 ms debounce, 700 ms maximum wait under continuous change (so the worktrees tab stays within its 1 s target).
- Ignores `.git/objects/`, `.git/logs/`, lock files, and paths matched by the worktree's `.gitignore` for `files_changed` (checked with the `ignore` crate's gitignore matcher, rebuilt when a `.gitignore` changes).
- Recursive watch of each work dir; on platforms where recursive watching is limited, falls back to the debouncer's polling mode at 2 s.
- Never sends more than one `ChangeSet` per debounce window.
- Dropping the watcher stops all watches.

## Tests

Tests create temp repositories and worktrees, touch files, commit, add and remove a worktree, and assert the expected `ChangeSet` flags arrive within 3 s; ignored files produce no event.

## Acceptance criteria

- No events for ignored files or `.git/objects`.
- CPU stays idle when nothing changes.
