# 15 — Branch and sync operations UI

Crate: `gitrooter-app`

## Goal

All branch and remote-sync actions from the toolbar, sidebar and history, with clear dialogs.

## Sidebar branch actions

Context menu on a local branch: Checkout, Merge into current, Rebase current onto, Create branch from, Rename, Push, Set upstream, Delete. On a remote branch: Checkout as new local branch, Merge into current, Delete from remote. Double-click checks out. A branch checked out in another worktree shows a worktree icon and cannot be checked out here (tooltip explains, with "Show worktree").

## Dialogs

- **Create branch**: name (validated with `git check-ref-format` rules), start point (current HEAD, or the selected commit/branch), "Check out after creating".
- **Checkout with uncommitted changes**: offer Stash and checkout, Bring changes along, Discard changes, Cancel.
- **Pull**: remote and branch, "Rebase instead of merge".
- **Push**: remote, branch, "Set upstream", "Force with lease" (danger style, confirmation), push tags toggle.
- **Fetch**: all remotes or one, "Prune".
- **Merge / Rebase**: shows source and target, fast-forward option for merge; on conflict switches to the Changes view with the conflict banner.
- **Delete branch**: warns if unmerged, offers force; option to also delete the remote branch.
- **Rename branch**: new name, also rename upstream toggle.

## Feedback

- Progress in the status bar for network operations; toasts on completion and failure; authentication failures offer "Sign in to GitHub".

## Acceptance criteria

- Every action available from toolbar, sidebar and history works and refreshes affected views.
- No destructive action runs without confirmation when `confirm_destructive` is on.
