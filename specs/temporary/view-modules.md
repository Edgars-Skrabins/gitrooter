# Temporary — Smaller files for Changes, Worktrees and History

Delete this file once the work is merged. Do this after `diff-panes.md`, which removes code that would otherwise be moved.

## Problem

`changes.rs`, `worktrees.rs` and `history.rs` are each more than 1,000 lines before tests. Loading, UI binding, selection and Git actions are mixed, so a small change means reading the whole file.

## Solution

Move code, do not redesign it. Each view keeps its struct, its `RepositoryView` implementation and its core state in the main file. The rest becomes `impl` blocks in child modules, grouped by what the user is doing. Child modules can use the private fields of their parent, so nothing has to become public outside the view.

| View | Main file keeps | New modules |
| --- | --- | --- |
| Changes | state, lists, selection | `bindings`, `diff` (load and show), `staging` (hunks and lines), `file_menu` (file actions, conflicts, tools), `commit` |
| Worktrees | state, entries, selection, rows | `bindings`, `summaries`, `activity` (live changes), `diff` (diff and commits), `base` (base branch), `cleanup` (locate and prune), `opening` (folder, terminal, window) |
| History | state, rows, selection | `bindings`, `loading` (pages and reloads), `commit_details` (commit and file diff), `navigation` (parents, jumps, scope and search) |
| Repository window | the controller, sidebar, reloads | `tasks` (running Git actions), `fetching`, `live_refresh` (watching and focus) |
| Branches | dialogs | `lookups` |

Rules:

- Items are `pub(super)` at most.
- Tests move with the code they test.
- No renames, no signature changes, no behaviour changes in the same commit.
- One commit per view.

## Done when

- No file in `windows/repository` has more than 600 lines before its tests.
- The diff of each commit is only moved code, `use` lines and visibility.
- All tests pass, including the window tests.
