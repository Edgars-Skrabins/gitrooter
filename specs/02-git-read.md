# 02 — Git read layer

Crate: `gitrooter-git`

## Goal

Fast, UI-agnostic reading of everything the app shows: repository info, refs, commit history with graph data, working-copy status, and diffs.

## Source of truth

- `gix` for repository discovery, refs, commit walking and object reading.
- The `git` executable for status (`git status --porcelain=v2 -z --branch`) and diffs (`git diff`), so results match real Git exactly, including filters, submodules and worktrees.
- A `GitCli` type locates the `git` executable (PATH, then common install locations), checks the version is ≥ 2.40, and runs commands with `LC_ALL=C`, `GIT_OPTIONAL_LOCKS=0`, no pager, no colour, and no console window on Windows (`CREATE_NO_WINDOW`).

## Public API

```rust
pub struct Repository;
impl Repository {
    pub fn open(path: &Path) -> Result<Repository>;
    pub fn info(&self) -> Result<RepositoryInfo>;
    pub fn branches(&self) -> Result<Vec<Branch>>;
    pub fn remotes(&self) -> Result<Vec<Remote>>;
    pub fn tags(&self) -> Result<Vec<Tag>>;
    pub fn stashes(&self) -> Result<Vec<Stash>>;
    pub fn log(&self, query: &LogQuery) -> Result<LogPage>;
    pub fn commit_details(&self, id: &CommitId) -> Result<CommitDetails>;
    pub fn status(&self) -> Result<WorkingStatus>;
    pub fn diff(&self, request: &DiffRequest) -> Result<Diff>;
    pub fn default_branch(&self) -> Result<Option<String>>;
}
```

Every function works when `path` is the main working tree or any linked worktree; `RepositoryInfo` says which.

## Data model

- `RepositoryInfo`: work dir, git dir, common dir, `is_bare`, `is_linked_worktree`, `head: Head` (`Branch(name)`, `Detached(CommitId)`, `Unborn(name)`), in-progress operation (`None`, `Merge`, `Rebase`, `CherryPick`, `Revert`, `Bisect`).
- `Branch`: name, full ref, `is_local`, `is_head`, target `CommitId`, upstream name, ahead/behind counts against upstream, and the path of the worktree that has it checked out, if any.
- `Remote`: name, fetch URL, push URL.
- `Tag`: name, target `CommitId`, `is_annotated`, message for annotated tags.
- `Stash`: index, message, `CommitId`, branch it was made on, time.
- `LogQuery`: start refs (default: all local branches, remote branches, tags, HEAD), `skip`, `limit` (default 500), optional path filter, optional text search on message/author/SHA.
- `LogPage`: `Vec<GraphRow>` plus `has_more`.
- `GraphRow`: commit summary (id, short id, parents, author name, author email, author time, subject), refs pointing at it, and lane data: the commit's column, its colour index, and the list of edges `(from_column, to_column, colour_index, kind)` drawn in this row, where kind is `Straight`, `MergeIn` or `BranchOut`. The lane algorithm keeps columns stable between pages.
- `CommitDetails`: full message, author and committer with times, parents, changed files with status and line counts.
- `WorkingStatus`: branch, upstream, ahead/behind, and `Vec<FileStatus>`; each has path, original path for renames, index state, work-tree state, and `is_conflicted`.
- `DiffRequest`: one of `WorkingTree { staged: bool }`, `Commit(CommitId)`, `Range { base, head }` (merge-base diff `base...head`), `RangeWorkingTree { base }` (base branch versus working tree including uncommitted changes); optional path filter; context lines (default 3); `ignore_whitespace`.
- `Diff`: `Vec<FileDiff>`; each has old/new path, status, `is_binary`, additions, deletions, and `Vec<Hunk>`; each hunk has header, old/new ranges and `Vec<DiffLine>` with kind (`Context`, `Added`, `Removed`, `NoNewline`), old/new line numbers and text.

## Performance

- `log` for 500 commits on a repository with 100k commits returns in under 300 ms on a mid-range machine.
- `status` delegates to Git; no extra scanning.
- Diffs over 5 MB or 20k lines per file are returned with a `truncated` flag and no lines.

## Tests

Integration tests build repositories with linear history, merges, branches, tags, stashes, renames, binary files, conflicts, an unborn branch, detached HEAD and a linked worktree, and assert every API above, including graph lanes for a known merge topology.

## Acceptance criteria

- All public functions covered by tests; clippy clean.
- No function blocks for longer than needed; nothing in this crate uses threads, async or UI types.
