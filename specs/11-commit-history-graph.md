# 11 — Commit history and graph

Crate: `gitrooter-app`

## Goal

A fast, readable commit history with a branch graph, like Sourcetree's log but cleaner.

## Layout

- Top: filter bar with branch scope (All branches, Current branch, a chosen branch), search field (message, author, SHA), and "Show remote branches" toggle.
- List columns: Graph, Description (ref pills then subject), Author (avatar initials and name), Date (relative, absolute in tooltip), Commit (short SHA). Columns resizable.
- Bottom (or right, toggled): details pane for the selected commit: full message, author, committer, parents (clickable), refs, changed files list; selecting a file shows its diff with the diff viewer (spec 13).
- An "Uncommitted changes" row at the top when the working tree is dirty; selecting it switches to the Changes view.

## Graph rendering

- Uses `GraphRow` lane data from spec 02.
- Each row draws its edges and the commit dot with `Path` elements; lane colours from the theme's graph palette; merge commits drawn as hollow dots; HEAD highlighted.
- Rows are virtualised in a `ListView`; pages of 500 commits load as the user scrolls near the end.

## Interaction

- Keyboard navigation with arrows; Enter opens details.
- Context menu on a commit: Checkout (detached), Create branch here, Create tag here, Cherry-pick, Revert, Reset current branch to here (Soft/Mixed/Hard), Copy SHA, Copy subject.
- Context menu on a ref pill: Checkout, Merge into current, Rebase current onto, Push, Delete.
- Double-clicking a branch pill checks it out.

## Acceptance criteria

- Scrolling 100k commits stays smooth (60 fps target, no visible stalls while paging).
- Graph lanes stay continuous across page boundaries.
- All context actions call spec 03 operations through `run_git_action`.
