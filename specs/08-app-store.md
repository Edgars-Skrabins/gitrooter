# 08 — App store: settings and repository registry

Crate: `gitrooter-store`

## Goal

Persist the user's settings, the list of repositories shown in the launcher, and per-repository window state.

## Location

- `directories::ProjectDirs::from("dev", "gitrooter", "GitRooter")`.
- Config dir: `settings.json`, `repositories.json`.
- Data dir: `window-state.json`, `logs/`.
- Writes are atomic: write to a temp file in the same folder, then rename.
- Every file carries `"version": 1`; unknown fields are kept on load and save; corrupt files are renamed to `<name>.corrupt-<timestamp>` and replaced with defaults, and the app is told so it can show a notice. When only some values cannot be read, the others are kept.

## Settings

```rust
pub struct Settings {
    pub theme: ThemePreference,
    pub clone_root: PathBuf,
    pub fetch_interval_minutes: u32,
    pub default_diff_context: u32,
    pub diff_ignore_whitespace: bool,
    pub git_executable: Option<PathBuf>,
    pub confirm_destructive: bool,
}
```

Defaults: `System`, platform clone root (see spec 07), 10, 3, false, None, true.

## Repository registry

```rust
pub struct RepositoryEntry {
    pub id: Uuid,
    pub path: PathBuf,
    pub display_name: String,
    pub group: Option<String>,
    pub pinned: bool,
    pub last_opened: Option<DateTime<Utc>>,
    pub trusted_programs: Vec<String>,
}
```

Operations: `add` (deduplicates by canonical path, and by common dir so a linked worktree resolves to its main repository), `remove`, `rename`, `set_group`, `set_pinned`, `touch_opened`, `list` (pinned first, then by last opened), `find_by_path`.

## Window state

Per repository id: window position, size, maximized flag, selected tab, sidebar width, splitter positions, the worktree tab's chosen diff mode and base branch, and what was not saved yet: the commit message, an unfinished amend and conflict choices. Saved on change with a 500 ms debounce by the app; the store just exposes `load` and `save`.

## Tests

Round trips, defaults, atomic writes, corrupt-file recovery, deduplication by path and by common dir, ordering.

## Acceptance criteria

- No data loss if the process is killed mid-write.
- All operations tested with a temp config directory.
