# 09 — Launcher window

Crate: `gitrooter-app`

## Goal

The first window: pick, add, clone or sign in, then open each repository in its own window.

## Layout

- Window 960×640, resizable, minimum 720×480.
- Left rail: app name and logo; sections "Repositories" and "GitHub"; at the bottom the account chip (avatar and login, or "Sign in to GitHub") and a settings button.
- Main area, "Repositories" section:
  - Header with a search field (filters by name, path, group) and buttons "Add local…", "Clone…", "New…".
  - List grouped by group name, pinned first. Each row: repository name, path (muted, middle-truncated), current branch, number of worktrees (badge), last opened (relative time). Row actions on hover: pin, open folder, remove from list.
  - Empty state with the three add actions.
- Main area, "GitHub" section (signed in): searchable list of the user's repositories (spec 07) with private/fork badges, language and updated time; "Clone" on each row. Signed out: a sign-in call to action.

## Actions

- **Open**: double-click, Enter, or the row's open button. Opens a repository window (spec 10), or focuses it if already open. Updates last opened.
- **Add local…**: native folder picker (`rfd`). Validates it is a Git repository; a linked worktree adds its main repository. Duplicates focus the existing entry.
- **Clone…**: dialog with URL field (pre-filled when coming from the GitHub list), destination folder with browse button, progress bar with phase text, Cancel. Opens the repository when done.
- **New…**: folder picker, then `git init`, then add and open.
- **Missing folder**: rows whose path no longer exists show a warning icon and offer "Locate…" or "Remove".
- **Sign in**: dialog showing the user code in large mono text with a "Copy code" button and "Open github.com" (opens `verification_uri` in the browser); waits for approval with a spinner and Cancel; closes on success. If the client ID is not configured, the dialog explains that and links to the README section.
- **Account menu**: account name, "Sign out".
- **Settings**: dialog with the fields from spec 08 and an About tab with version, MIT license, and the "Made with Slint" badge.

## Behaviour

- Closing the launcher keeps open repository windows running; the launcher can be reopened from any repository window's menu.
- Keyboard: Ctrl/Cmd+O add local, Ctrl/Cmd+Shift+O clone, Ctrl/Cmd+F focus search, arrows and Enter in the list.

## Acceptance criteria

- All actions work end to end; errors appear inline or as toasts.
- List stays responsive with 500 registered repositories.
