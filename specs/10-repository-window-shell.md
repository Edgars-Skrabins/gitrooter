# 10 — Repository window shell

Crate: `gitrooter-app`

## Goal

The window for one repository: toolbar, sidebar, main tabs, live refresh, and the state plumbing every repository feature plugs into.

## Layout

- Title: `<repo name> — <current branch>`; window state restored from spec 08.
- **Toolbar**: Fetch, Pull, Push (with ahead/behind counts), Branch, Stash, Open in terminal, Open folder, and a menu (Show launcher, Settings, Close). Buttons show a spinner while their operation runs.
- **Sidebar** (resizable), collapsible sections: Workspace (History, Changes, Worktrees, each with a count badge), Branches (local, as a tree split on `/`), Remotes (each remote's branches as a tree), Tags, Stashes. A filter field at the top filters every section.
- **Main area**: one view at a time, chosen from the Workspace section or with Ctrl/Cmd+1/2/3: History (spec 11), Changes (spec 12), Worktrees (spec 14).
- **Status bar**: current branch, upstream and ahead/behind, in-progress operation banner (merge/rebase with Continue and Abort), background task progress.

## State

- A `RepositoryController` owns: `Repository` handle, cached `RepositoryInfo`, branches, remotes, tags, stashes, status, worktrees, and the watcher (spec 05).
- `ChangeSet` events trigger targeted reloads: refs → branches, tags, history refs; worktrees → worktree list; index/files of the current worktree → status; operation → info. Reloads are coalesced so only one of each runs at a time.
- Auto-fetch every `fetch_interval_minutes`, silent unless it fails twice in a row.
- Window focus triggers a status refresh.

## Shared UI services

- `Toasts`: success, info, error with a details expander for Git's stderr.
- `ConfirmDialog` for destructive actions when `confirm_destructive` is on.
- `run_git_action(label, work)`: runs a write operation off-thread, shows progress in the status bar, shows a toast on failure, triggers the relevant reloads on success.

## Acceptance criteria

- Opening a repository with 50 branches and 20 worktrees shows the window in under 500 ms, with sections filling in as data arrives.
- Changes made outside the app (commits, branch switches, new worktrees) appear without manual refresh.
- Several repository windows can be open at once, each independent.
