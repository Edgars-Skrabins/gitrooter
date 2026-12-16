# 04 — Worktrees core

Crate: `gitrooter-git`

## Goal

A complete, fast model of every worktree of a repository, discovered automatically, with the data the worktrees tab needs.

## Discovery

- `Repository::worktrees() -> Result<Vec<Worktree>>` runs `git worktree list --porcelain -z` from the repository's common dir, so it returns the same list whichever worktree the repository was opened from.
- No folder selection is needed; Git's own registry is the source of truth.

## Data model

`Worktree`:
- `path`, `is_main`, `is_current` (the one this window was opened from)
- `head: Head` (branch, detached commit, or unborn)
- `head_commit`: id and subject
- `is_bare`, `is_locked` with reason, `is_prunable` with reason
- `state`: `Ok`, `Missing` (registered but the folder is gone or moved), `Prunable`
- `last_modified`: newest mtime among the worktree's changed files, falling back to its HEAD commit time

`WorktreeSummary` (computed per worktree, on demand):
- counts of staged, unstaged, untracked and conflicted files
- ahead/behind against its upstream, and against a chosen base branch
- in-progress operation

## Operations

- `worktree_summary(path, base_branch) -> Result<WorktreeSummary>`
- `worktree_diff(path, mode) -> Result<Diff>` where mode is `Uncommitted` (staged and unstaged changes against HEAD, plus untracked files shown as added) or `Against { base_branch }` (merge base of base branch and the worktree's HEAD, versus the working tree including uncommitted changes)
- `repair_worktree(new_path)` runs `git worktree repair <new_path>` (the "Locate…" action)
- `prune_worktrees(dry_run)` returns what would be or was pruned

## Base branch

- `Repository::default_branch()` resolves the main branch: `refs/remotes/origin/HEAD` target, else local `main`, else `master`, else the current branch of the main worktree.

## Performance

- Listing worktrees takes under 50 ms for 50 worktrees.
- Summaries run independently per worktree so the UI can fill them in as they arrive.

## Tests

Integration tests with a main worktree and several linked ones: on branches, detached, locked, a deleted folder (`Missing`, prunable), a moved folder repaired with `repair_worktree`, and both diff modes including untracked files.

## Acceptance criteria

- All functions tested, including both diff modes and repair/prune.
- The same `worktrees()` result whether opened from the main or a linked worktree.
