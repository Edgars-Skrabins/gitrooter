# 16 — Stashes, tags and remotes UI

Crate: `gitrooter-app`

## Goal

Manage stashes, tags and remotes from the sidebar.

## Stashes

- Sidebar lists stashes (message, branch, relative time). Selecting one shows its diff in the main area (diff viewer, spec 13).
- Toolbar "Stash" opens a dialog: message, include untracked, keep staged changes.
- Context menu: Apply, Pop, Drop (confirm), Create branch from stash.

## Tags

- Sidebar lists tags, newest first; selecting one jumps to its commit in History.
- Create tag dialog (from History or sidebar): name, commit, annotated toggle with message, push after creating.
- Context menu: Checkout (detached), Push, Delete locally, Delete from remote, Copy name.

## Remotes

- Sidebar "Remotes" header menu: Add remote. Each remote's menu: Fetch, Edit URL, Rename, Remove (confirm).
- Add/edit dialog: name, URL, separate push URL toggle.

## Waves

Spec 16 runs in two parts: the dialogs and controller wiring for stashes, tags and remotes ("16-core") can start in wave 4 alongside spec 10, as long as they only use the shell's public services; the sidebar integration finishes in wave 6.

## Acceptance criteria

- Every action works and refreshes the sidebar and history.
- Stash diff renders with the shared diff viewer.
