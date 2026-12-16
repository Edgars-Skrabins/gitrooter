# 14 — Worktrees tab

Crate: `gitrooter-app`

## Goal

The feature that sets GitRooter apart: every worktree of the repository at a glance, what branch each is on, how much has changed, and its diff, updating live while agents work.

## Layout

- **Worktree list** (left, resizable):
  - Sort: last activity (default), name, branch. Filter field.
  - Each row: folder name (bold), branch pill (or "detached at abc1234"), path muted and middle-truncated, change counts (staged / unstaged / untracked / conflicts as small coloured badges), ahead/behind against base branch, last activity as relative time, and markers for main worktree, current window's worktree, locked, in-progress operation.
  - A row pulses briefly when its files change.
  - Missing worktrees appear in a "Missing" group with "Locate…" (folder picker, then `repair_worktree`) and "Prune".
  - Footer: "Prune stale worktrees" (shows what will be pruned, then confirms).
- **Detail pane** (right):
  - Header: folder name, branch, path with "Open folder", "Open in terminal", "Open in new window" (opens a repository window rooted at that worktree), "Copy path".
  - Diff mode switch (segmented control): **Uncommitted** | **Diff against [branch ▾]**. The branch dropdown lists local and remote branches, defaults to the repository's main branch (spec 04), and remembers the choice per repository.
  - Summary line: files changed, additions, deletions, commits ahead of base.
  - In "Diff against" mode, a collapsible list of commits on the worktree's branch since the merge base.
  - The diff, using the diff viewer (spec 13), read-only.

## Live updates

- Worktree list reloads on `worktrees_changed` and `refs_changed`.
- A worktree's summary reloads on `index_changed`/`files_changed`/`operation_changed` for its work dir.
- The selected worktree's diff reloads on the same events, keeping the scroll position and expanded files.
- Summaries for all worktrees load in parallel, at most 4 at a time; rows show a skeleton until theirs arrives.

## Acceptance criteria

- With 20 worktrees and agents editing files in several of them, the list and the selected diff update within 1 s of a change, without UI stalls.
- Both diff modes match `git diff` output for the same comparison.
- Locate… and Prune work and update the list.
