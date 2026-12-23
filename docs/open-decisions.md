# Open decisions

Questions and choices collected while building, for the owner to settle. Each entry says what was done in the meantime.

## GitHub

- Sign-in is by personal access token or SSH only, as the owner asked. Browser sign-in (OAuth device flow) was removed; it is in the Git history before this change.
- Several accounts can be added, each with a token or an SSH key. The list is in `accounts.json` without any token; tokens stay in the keychain. The account that was signed in before is taken over once.
- When the default account has no token, the first account with one is used for HTTPS remotes, the repository list and pull requests. An account whose token was refused is not used until it gets a new one; another account does not step in for it.
- The SSH key of the default account is given to Git through `GIT_SSH_COMMAND`, so only GitRooter uses it. It is left out when a repository also has SSH remotes on other servers, because Git takes one key for all of them, and when `core.sshCommand` or `GIT_SSH_COMMAND` is set.
- Adding an SSH key connects to github.com once to check the key and find the account's name. Keys with a line in `~/.ssh/config` can be tried by SSH as well.
- Without a token, Git's own saved credentials still work for HTTPS remotes on github.com, but Git Credential Manager may not open a browser sign-in there. Other hosts are left as Git configures them.
- The clone dialog switches a github.com address between HTTPS and SSH and remembers the choice.
- SSH questions (unknown server, key passphrase, server password or code) open in a small window. The app runs itself through `SSH_ASKPASS` for this. Passphrases are not saved. Automatic fetching never asks. Anything SSH asks that is not recognised is refused.
- For github.com the window compares the fingerprint with the ones GitHub publishes, which are built into the app and have to be updated if GitHub changes its keys.
- A repository's own hooks can read the token from the environment while Git runs. Kept on purpose: programs of the same user can read the keychain anyway, and Git LFS needs the login in its hook.

## Performance targets missed

- Listing 50 worktrees takes about 64–71 ms on Windows against a 50 ms target; nearly all of it is the `git worktree list` process. Meeting it means reading worktrees with gix instead of the CLI.
- Under continuous file changes the watcher delivers an update after at most 700 ms (was 2 s), which leaves about 300 ms of the worktrees tab's 1 s target for loading summaries. Agents that write without pause cause up to three refreshes every two seconds per worktree; raise `MAX_WAIT` in `gitrooter-watch` if that costs too much CPU.

## Design system

- The interface uses the font of the system (Segoe UI on Windows). Code can use one of the fonts that come with the app, see "Themes".

## App foundation

- Focusing an already open window and watching window moves and resizes use Slint's `unstable-winit-030` feature. The alternative is platform code through raw window handles, or polling the window geometry.
- Opening a repository window, including `gitrooter <path>`, adds the repository to the registry and marks it opened. The alternative is opening unregistered repositories without saving them.
- Repository window position is saved in physical screen pixels and size in logical pixels; a window that would open mostly off screen is centred on the main monitor.
- Log files rotate daily and the last 14 are kept; the default level is `info`, overridable with `RUST_LOG`.
- Slint code is compiled into the `gitrooter-app` library (`slint::include_modules!` in `lib.rs`) so windows, controllers and `AppContext` are a public API; the binary only parses arguments and starts the event loop.
- `spawn_ui_task` hands results back with `slint::invoke_from_event_loop` as spec 00 says, so the apply closure must be `Send`. The alternative is `slint::spawn_local`, which would allow closures that capture `Rc` state.
- A changed `git_executable` setting takes effect on the next start.

## Known gaps

- Staging, unstaging or discarding single lines at the end of a file without a final newline never joins two lines: when a chosen line ends up after the unterminated one, the missing newline is added with it (a removed and an added line that differ only in the final newline count as one change). Removing only the final newline while keeping the lines after it is refused with a message, because no such file exists.

## Git credentials

- The GitHub token is not in the environment of Git or of the hooks it starts. The askpass program reads it from the keychain when Git asks for the password of the GitHub host. A hook that needs the login, such as Git LFS, can still ask the same way, so a repository with a malicious hook can get the token on purpose. Every program of the same user can read the keychain anyway. Alternative: turn hooks off for pushes, which breaks Git LFS.

## Worktree diffs

- The temporary index for worktree diffs now lives in the worktree's own git dir as `gitrooter-index-<random>.lock`, created with `create_new` and always removed. The `.lock` suffix is deliberate: the file watcher already ignores `*.lock` entries, so the temporary file does not trigger a worktree refresh. Alternative: teach `gitrooter-watch` to ignore a dedicated name.

## Commit graph

- Without a commit-graph file the log walks by commit time and only switches to topological (date) order when the lane layout meets a parent that was already drawn (clock skew). When that first happens on a later page, the pages before it keep their order, so in a skewed repository rows can, rarely, be repeated or missing where the order changes. Alternative: always walk in topological order, which explores the whole history before the first row when no commit-graph exists (about 440 ms for 100,000 commits).
- GitRooter reads an existing commit-graph file but does not write one. Writing it would make the first page of a skewed repository quick, but it changes the user's `.git` folder.

## Worktree pruning

- `prune_worktrees(false)` still prunes everything git considers prunable at that moment. The UI should confirm a dry-run list and then call `prune_worktrees_matching`, which removes only the confirmed entries whose folder and `gitdir` target are still missing and which are not locked.

## Diff viewer

- Slint's generated types come from the library (`slint::include_modules!()` in `lib.rs`), so the diff adapter in `diff_view` can build Slint models.
- Every diff row has the same height (`Theme.diff-row-height`, 24 px at the default font size), so jumping to a file and drag selection in the gutter land on exact rows. With wrapping on, rows grow and both become approximate.
- Wrapped lines are drawn as plain text without syntax colours or changed-range marks: a row of span `Text` elements cannot wrap, and Slint 1.19's `StyledText` has no per-range background and parses markdown. Without wrapping, lines use coloured span `Text` elements.
- Tabs are expanded to 4 columns; wide characters count as one column when sizing the horizontal scroll range.
- Highlighting a whole 20k-line diff takes about 2 s on a background thread (release build). Visible hunks go first, but colours further down can take that long to appear.

## Themes

- Settings has a theme (GitRooter, High contrast, GitHub, Coffee, Paper, Nature, Grey, Amber) and, next to it, System, Light or Dark. Every theme has a light and a dark version in its own file in `ui/themes`.
- Picking a theme, a font size, corners or diff colours shows it in every open window right away. Cancel, or closing the window with the dialog, brings the saved one back.
- The font size goes from 12 to 18, 14 by default, and applies to code too. `Theme.text-size` sets it, and `Theme.scaled` makes rows, buttons, icons and fixed widths grow with it. Spacing and the smallest window size stay the same.
- The corner radius goes from 0 to 12, 6 by default. `Theme.corner-radius` sets it for buttons and fields. Dialogs and menus get a little more, and what is inside them a little less, so the gap in the corner stays even. Checkboxes and labels stop at 5, so they never become circles. Dots, avatars and spinners stay round; toggles and progress bars become square only at 0.
- Four code fonts come with the app (JetBrains Mono NL, Fira Mono, Source Code Pro, IBM Plex Mono), regular and bold, about 1.5 MB together. None of them joins characters such as `->` into one sign. The font of the system stays the default. Cascadia Mono is left out because its one file is as large as two of the others together.
- Changed lines have a coloured background or only coloured text. With text only, changed lines lose their syntax colours and changed words are underlined. The + and - signs stay in both.
- The colours for added and removed lines are stored separately for light and dark themes. Without one, the theme's own is used. Settings warns when a colour has less than 4.5 to 1 contrast, but allows it.
- "Reset appearance" fills in the defaults for everything on the Appearance tab. It is saved with Save, like any other change.
- Amber's warning colour is yellow, so warnings and changed files stand out from its accent.
- At size 18 in the smallest window everything can be reached, but some toolbar labels are shortened.
- FemtoVG and the software renderer draw text almost the same. Skia (tried in a test build) draws the same letters with the same grey edges, so there is no reason to switch: it needs a download of about 25 MB to build.
- A window test checks the contrast of text on its background in every theme: at least 4.5 to 1, and 7 to 1 for High contrast (button labels keep 4.5).
- Added, removed and warning colours keep their usual hues in every theme, also in Grey, so diffs stay easy to read.
- The title bar is drawn by the system, so it is light or dark but does not take the theme's colours.

## Repository window

- The window is at least 900 px wide; below that the toolbars do not fit.
- When reading the repository fails, one message stays until a later refresh works.
- Changes, Worktrees, Pull requests and Stashes show a number in the rail. Worktrees leaves out the ones whose folder is missing. Unpushed commits are on the Push button.
- The Settings dialog and the update dialog open in the window they were asked for in (`ui/settings`, `src/windows/settings`). Only one window has Settings open at a time; asking for it elsewhere goes to that window, so two dialogs cannot overwrite each other.
- Errors while saving the settings show in the window the change came from.
- Views are created with `if` on the selected tab, so a view's Slint elements are rebuilt on every switch; view state belongs in the view's global and its Rust struct. Keeping all three alive with `visible` made the split view's height-for-width layout recurse through wrapped text.
- Background results reach the controller with `slint::spawn_local` (awaiting the Tokio join handle) so they can use `Rc` state; watcher events and git progress travel over Tokio unbounded channels, which needs Tokio's `sync` feature.
- The Fetch, Pull and Push buttons open dialogs (see "Branch and sync"). Commit and push still pushes with defaults: the current branch to its upstream remote, or `origin`, setting the upstream.
- A failed dialog action keeps the dialog open and shows the error toast.
- Success and info toasts close after 5 s; error toasts stay until dismissed; at most 4 are shown.
- Automatic fetch reports only the second failure in a row, once per streak.
- Remote nodes start collapsed, every other section and folder starts expanded; the collapsed state is not saved.
- Opening a 70-branch, 21-worktree repository (debug build): window shown 20 ms after the controller starts, all sections filled after about 230 ms. Process start to a visible window is about 3 s in a debug build with the software renderer, which is outside the controller.

## Layout

- The rail on the left switches between History, Changes, Worktrees, Pull requests, Branches and Stashes. It replaced the sidebar with the branch tree, so diffs get its width.
- The current branch is always at the top left. Clicking it, or Ctrl+B, opens a list to switch branches. Everything else about branches, tags and remotes is in Branches.
- Branches shows what each branch adds: its commits that the base branch does not have, or its latest commits for the base branch itself.
- A folder in Branches is only part of the names of its branches. "New folder" therefore asks for its first branch as well.
- The bar at the bottom shows the keys of the current screen. Clicking an entry does the same. It can be turned off in Settings.

## Repository tabs

- A window can hold several repositories. Opening one from the launcher or a terminal makes a new window; Ctrl+T or + adds a tab. With one repository there is no tab row, and + is in the toolbar.
- A repository is open once. Opening it again goes to its window and tab.
- Tabs that are not shown keep running: automatic fetch, a commit in progress and texts that were not saved. They never take the keyboard.
- Each tab is its own `RepositoryWindow` component. All of them share one window, which shows the root of the selected one (`tab_window.rs`). This uses Slint's experimental `new-with-existing-window`, turned on in `.cargo/config.toml`, and `WindowInner::set_component` from its private interface, so check it when Slint is updated. The alternative is one hidden window per tab, which flickers and cannot keep its place on Wayland.
- For the same reason the code fonts are registered from `code_fonts.rs`: importing them in `.slint` files creates a window for every component.
- The place and size of the window are saved for the repository whose tab is shown. Open tabs are not remembered.

## Groups

- "Open group" in the launcher opens the repositories of a group as tabs of one window, from top to bottom, including pinned ones. Changing the tabs does not change the group.
- The order is changed by dragging, with Alt+Up and Alt+Down, or from the menu. Repositories that were never moved come last, by name.
- "Save tabs as group" replaces what the group contained and says which repositories leave a group because of it. A repository is in one group at most.
- Opening a group leaves out repositories that are already open elsewhere, whose folder is missing, or that run programs of their own, and says so. The question about programs is only asked when such a repository is opened by itself.

## Settings per repository

- "Repository settings…" in the menu of a repository window has a name, a tab colour, author name and email, a GitHub account, the fetch interval, diff context, whitespace and the branch that worktrees are compared with. Empty fields follow the general settings.
- Author name and email are written to the repository's Git configuration, so terminals and agents use them too. The SSH key of a chosen account is written to `core.sshCommand` for the same reason, unless the repository already has one of its own.
- Removing an account leaves that `core.sshCommand` in place, because the key file still works.
- Worktrees that are open in their own window use the settings of their repository.
- The tab colours are those of the commit graph, so they fit every theme. The name is always next to the colour.

## Launcher

- If the Git chosen in Settings cannot be used, the one on the PATH is used and a notice says so.
- The store reads `GITROOTER_CONFIG_DIR` and, when set, keeps every store file (settings, registry, window state, logs) in that one folder. It exists for testing with a throwaway store; there is no command-line flag for it.
- "Locate…" uses a new `RepositoryRegistry::relocate`, which keeps the entry's id, pin, group and last-opened time. Locating onto a folder that is already listed shows that entry instead and leaves the missing one in place.
- Groups can be set from the row's context menu ("Set group…"); spec 09 lists grouping but no way to set a group. Pinned repositories form their own "Pinned" section regardless of group; ungrouped ones go under "Other", and headers are hidden when nothing is pinned or grouped.
- The worktree badge counts the folders in `<common dir>/worktrees` plus the main worktree instead of running `git worktree list`, so 500 rows do not start 500 Git processes. Prunable worktrees are still counted.
- Branch and worktree count load in batches of 32 on blocking tasks and refresh every minute together with the relative times.
- The launcher's background work uses `spawn_ui_task` and `spawn_ui_future`; its state sits in an `Rc<RefCell<_>>` like the repository window's. Opening a repository from background results goes through the window's `open-repository` callback, which holds the `AppContext`.
- File and folder pickers use `rfd::AsyncFileDialog` driven by `slint::spawn_local`, without a parent window (Slint's `raw-window-handle-06` feature is not enabled), so the dialog is not modal to the launcher.
- Paths are middle-truncated in Rust to a character budget the list computes from its width and an estimated monospace character width (0.56 em); Slint has no middle elision.
- "Copy code" copies through a hidden read-only `TextInput` (`select-all` + `copy`), so no clipboard crate was added.
- The About tab uses Slint's `AboutSlint` widget on a card with Slint's own palette background, because its logo follows the OS colour scheme rather than the app theme.
- Launcher-specific sizes (rail width, row heights, column widths) live in `ui/launcher/launcher_metrics.slint` instead of `theme.slint`, to avoid editing the shared theme while the repository window was built in parallel. They could move into `Theme`.
- The launcher uses the same toast stack as the repository window. Its success and info messages close after 5 s, warnings and errors stay until dismissed.
- Removing a repository from the list does not ask for confirmation, since nothing on disk changes.
- Cloning also fetches submodules, nested ones included. A submodule that cannot be fetched is named in a warning and the clone is kept; `git submodule update --init --recursive` in a terminal tries again. Cancelling removes the whole clone, also when only submodules were left. Submodules get the same credential as the clone, so one on another host relies on the user's own credential helper.
- Pull and checkout do not update submodules.
- The GitHub list (signed in) could not be checked visually: no access token was at hand.

## Changes view

- Conflicted files are listed only in the Conflicts section, not in Unstaged or Staged. A file selected when nothing else is selected is picked conflicts first, then unstaged, then staged.
- When the selected file leaves its list (for example after staging it), the file in its place is selected; if the list is empty the same path is selected in the other list.
- Untracked files are diffed by Git through a temporary index (intent-to-add), so line endings and filters match what `git add` would store and the real index is not touched. Files over 5 MB are not read and show as too large. Staging only some of its lines builds a new-file patch from the selected lines.
- Discards (file, hunk, lines), Use ours and Use theirs go through the shell's confirmation, which honours the `confirm_destructive` setting. Alternative: always confirm discards regardless of the setting.
- Discarding a staged file unstages and then discards it (staged and unstaged changes); for a staged rename both paths are restored.
- Ignore file adds an anchored, escaped pattern (`/path`), Ignore extension adds `*.ext`; both append to the work tree's root `.gitignore`, keep its line endings and skip patterns already present. They are offered for tracked files too, even though ignoring does not untrack them.
- Copy path copies the repository-relative path; Open file and Show in folder use the system opener (Show in folder opens the containing folder without selecting the file).
- External diff and merge tools run `git difftool --no-prompt` / `git mergetool --no-prompt` without a console; terminal-based tools are refused with a message.
- When a hunk changes line endings, a row under its header says so and names the direction, also when text changed as well. Ignore whitespace hides such changes, as before.
- When the window is too low for all three file lists, they scroll together and the commit box keeps its size. Each list then shows up to 50 rows at full height; a longer one scrolls by itself, and the other lists are reached by scrolling over a heading or with the scroll bar.
- The flat/tree choice per list, unified/split and wrap are saved per repository in `view_choices`; context lines and ignore whitespace last for the session only and start from the settings.
- Amend saves the current draft and fills in the last commit's message; turning Amend off restores the draft. Unsaved commit messages, an unfinished amend and unsaved conflict choices are kept with the window state, so they are back after the window or the app is closed. An unfinished amend is only resumed while its commit is still the last one. If the last commit changes while Amend is on, Amend turns itself off with a notice (see Review fixes).
- Commit is disabled while conflicts remain; Commit and push pushes the committed branch after a successful commit and needs a remote.
- Stage all uses `git add -A` unless there are conflicts, in which case only the unstaged paths are staged so conflicts are not marked resolved by accident.
- Context menus have no icons, since the entries are built in Rust and the icon set is only reachable from Slint.
- The running app could not be clicked during verification (no input automation for it), so line selection, context menus and keyboard handling were verified through unit tests of the same Rust paths rather than in screenshots.

## Worktrees tab

- The main worktree is pinned to the top of the list in every sort order; the others sort by last activity (newest change, falling back to the HEAD commit time), name or branch, with detached worktrees last when sorting by branch.
- Ahead/behind on each row is measured against the base branch chosen in the detail pane, so changing the base reloads every summary. Alternative: always compare rows with the default branch.
- "Open in new window" for a linked worktree opens a window rooted at that worktree under a window id derived from the repository's id and the worktree path; the registry keeps one entry for the repository (spec 08 resolves worktrees to the main repository). `AppContext::open_repository_entry` was split out of `open_repository` for this.
- Summaries and the selected diff only load while the Worktrees tab is shown; changes that arrive meanwhile are queued and loaded when the tab is shown again.
- The Missing group sits below the scrolling list because a Slint `ListView` accepts a single repeater. It has its own scrolling list, at most five rows high, and a header with the count that collapses it; the collapsed state is not saved.
- Prune is enabled only for missing, unlocked, prunable worktrees, matching what `prune_worktrees_matching` will remove; a missing worktree that is locked shows a lock and a disabled Prune.
- The diff viewer's context lines and ignore-whitespace options are hidden in this tab because `worktree_diff` takes no options.
- Paths are middle-truncated in Rust using a character budget computed from the list width and an average character width, so the cut is approximate with proportional fonts.
- A summary that fails (for example a worktree with a broken `.git` file) shows "Status unavailable"; an unknown base branch falls back to a summary without base counts.
- The commit list under "Diff against" shows at most 200 commits; the header shows the full ahead count.

## Release build

- The app icon is the design system's `logo` drawn in white on a rounded blue square (`#3a7be0` to `#1f58b4`), kept as `crates/gitrooter-app/assets/icon.svg`. `tools/icon-gen` (its own Cargo workspace, outside the app's, using `resvg`) renders it to `icon.ico` (16, 24, 32, 48, 64 and 256 px, PNG-compressed entries) and a 512 px `icon.png`; both are committed so builds need no generator. A designed icon can replace the SVG later.
- The Windows icon is embedded by `winresource` without its default `toml` feature. It uses the Windows SDK's `rc.exe`.
- Every window sets `icon` to the 512 px PNG so Linux and macOS show it too. The PNG is embedded in the binary.
- The workflow runs on pushes to `main` and on all pull requests (task brief). It installs the pinned toolchain with `rustup toolchain install` (reads `rust-toolchain.toml`) rather than a third-party toolchain action. Artifacts are named `gitrooter-Windows`, `gitrooter-Linux` and `gitrooter-macOS`.
- No test opens a window or touches the keychain, so the Linux job runs without `xvfb-run`. The Linux package list also covers Slint's linuxkms backend (udev, libinput, gbm, drm, libseat), which is in Slint's default features.
- Releases are started by hand and are for Windows and Linux. The Linux packages are built on Ubuntu 22.04, so they run on systems with glibc 2.35 or newer, and are started once on Debian 13 and Ubuntu 24.04 before they are published. Debian 12 and Ubuntu 22.04 come with a Git older than 2.40, so the `.deb` does not install there. macOS can be added to `release.yml` later.
- On Linux the app says when there is a new version and links to its page. It does not replace itself, because a `.deb` needs the administrator password.
- The licences of the code fonts are in `packaging/license.txt`, which the installer and the `.deb` contain.
- macOS is not checked on GitHub, because no free Mac was available in several tries. It has never been built.
- The release binary is about 40 MB with thin LTO and stripped symbols. `opt-level = "s"` or `panic = "abort"` would shrink it further; not done.

- `packaging/installer.nsi` is the installer template of cargo-packager 0.11.8 (MIT or Apache-2.0, CrabNebula Ltd. and the Tauri Programme) with the "Command line" page and the `PATH` steps added. Compare it with the original when cargo-packager is updated.
- The C runtime is linked statically (`.cargo/config.toml`), because `VCRUNTIME140.dll` is not on every PC.

## Command line and updates

- Before a repository is opened, its own Git settings (includes, worktree settings and checked out submodules too) are searched for programs, such as `core.fsmonitor`, filters, `core.sshCommand` or a `reference-transaction` hook. If there are any that were not trusted before, the launcher asks first. Trust is kept per repository and asked for again when a program is added or changed. Usual values (Git LFS, plain credential helpers) are not asked about. Settings changed while the window is open, what a trusted script contains, and hooks that only run on an action like committing are not checked.
- The same question covers the repository's own connection settings that could send the GitHub token elsewhere: `http.*` proxy, certificate, `curloptResolve` and `extraHeader` settings and `remote.*.proxy`. They still work once trusted; the user's own global settings are never asked about. Alternative: ignore them whenever the token is used.
- Opening a file that would run (programs, shortcuts, scripts whose default app is an interpreter) shows it in its folder instead.
- Only one GitRooter runs per settings folder. A later start hands its folder over through a local port with a random token; `cargo run` therefore opens its window in a GitRooter that is already running. Set `GITROOTER_CONFIG_DIR` to run a development build next to it.
- In release builds a start with a folder starts the app again without a terminal, so Git Bash is not blocked and closing the terminal does not close the app. Debug builds stay attached and do not look for updates by themselves.
- Updates are checked against the SHA-256 that GitHub lists for the file. That protects against broken downloads, not against someone who can publish releases. Signed updates are waiting for the owner: a key kept in GitHub would not help, so it has to stay on the owner's PC, needs a backup, and adds one manual step to every release. Until then, two-factor sign-in on the GitHub account is the protection.
- After an update the app starts with the launcher; the repository windows that were open are not opened again.
- Updating needs a release, so nothing is offered until the second one is published.

## Review fixes

- With wrapping on, the diff viewer estimates the first visible row (for the current file and colouring priority) and the scroll target of a file from the scroll fraction times the row count, because Slint's ListView does not expose per-row positions. Files with many wrapped lines make the estimate drift; exact tracking needs measured row heights.
- Lines longer than 2,000 characters are cut at 2,000 with a " … line truncated (N chars)" marker and shown without syntax colours or changed-range marks; lines whose colouring would need more than 512 segments are also shown plain. Copying a selection still copies the full line.
- Collapsed files are queued for colouring after the visible ones, and expanding a file moves its hunks to the front of the queue.
- Opening a folder resolves it to its work tree root before registering; a linked worktree resolves to its main repository (matching the launcher's Add and spec 08). Discovery, registry writes and settings writes run on background tasks; a failed settings write shows a toast in the launcher instead of an error in the settings dialog.
- When opening fails (for example a deleted folder), the launcher is shown with a toast, whichever window asked.
- A GitHub token now only overrides credential helpers for `https://github.com` (`-c credential.https://github.com.helper=`), so other remotes keep the user's helpers. Push uses the credential of the target remote, Pull the upstream's remote (any GitHub remote when there is no upstream), Fetch all remotes any GitHub remote.
- Fetch, Pull, Push and automatic fetch share one lock per window: manual actions wait for each other, automatic fetch is skipped while any of them runs. Changing the fetch interval reschedules every open window at once.
- Live refresh starts from the repository paths found when the window opens, independent of the first Info load; if watching fails it is retried every 30 s and the toast is shown once.
- A saved window position that is less than half visible on the connected monitors is dropped: the window is centred on the primary monitor and shrunk to fit it.
- Closing the launcher during a clone asks first; after confirming, a clone is cancelled and the launcher stays open (showing "Cancelling…") until the partial folder is removed. Quitting waits up to 8 s for background tasks (was 2 s) so partial-folder cleanup can finish.
- A background task that panics finishes its reload or action with "The background task stopped unexpectedly." so buttons and reloads are released; a panicking reload also shows an error toast.
- Startup failures (Git missing or too old, store not readable) show a native message box and exit with a failure code.
- Amend remembers the commit it was turned on for. When the last commit changes (an agent committed), Amend turns off with a notice that stays until dismissed; the earlier draft comes back, or the message stays if it was edited. Right before amending, HEAD is read again and the amend is refused if it moved; a commit landing in the few milliseconds between that check and `git commit --amend` is still possible. Closing that gap means building the commit with `commit-tree` and `update-ref` with the expected old value, which skips commit hooks.
- Before any hunk or line is staged, unstaged or discarded, the file is diffed again and the selected hunks must have the same lines at the same positions, also when confirmations are off. Otherwise nothing is changed, a message asks to review the diff again, and the diff reloads. Staging one hunk and then another before the diff has refreshed can trigger this too; repeating the click works.
- Discarding a file added with `git add -N` removes it from the index and deletes it, with the "cannot be recovered" warning. It is deleted even if it matches `.gitignore`.
- Discarding a deleted file is refused when files Git does not know are in its place, and discarding a submodule or nested repository is refused too. Alternative: name the files in the question and delete them.
- Worktree diffs leave out untracked items Git cannot add or read (a nested repository without commits, a file named `nul`, a file locked by another process) and name them in a bar above the diff. A failing diff is retried twice; if it still fails the last good diff stays visible with a notice and is tried again every 15 s.
- "Locate…" accepts only a folder whose `.git` file points to the missing worktree's own entry, so a copy of another worktree is refused. A folder that lost its `.git` file cannot be relinked this way.
- Git actions of one window run one at a time in the order they were requested. Fetch, pull and push give up their place once they start, so a slow network does not block staging. Commands that write the index also wait up to 0.6 s for another process to release `index.lock`.
- Holding Delete or Backspace discards one file only; holding Space still stages file after file.
- Disabled buttons that keep the keyboard focus swallow Space and Enter instead of passing them on. In the Changes view the single-key shortcuts work only while the file lists themselves have the focus.
- History keeps the first visible commit in place when commits are added above it or the "Uncommitted changes" row comes and goes, except when scrolled to the very top. While the History tab is hidden it does not load; it catches up when shown.
- Moving onto "Uncommitted changes" with the keyboard only selects it; a click or Enter opens the Changes tab.
- A force push carries the local and remote commits the Push dialog showed. If either moved, nothing is pushed and the dialog opens again with a new count. The count and the lease rest on the last fetch, so a remote branch this repository has never seen must not exist on the remote. Alternative: fetch when the dialog opens.
- Pull no longer runs `git pull`. It fetches the chosen branch into a temporary ref (`refs/gitrooter/fetched-*`, deleted right after), then merges or rebases that commit once the branch and commit named in the dialog are confirmed. Merge commits read "Merge remote-tracking branch 'origin/main'" instead of naming the remote's URL. `pull.ff` is still followed, and a rebasing pull still leaves out commits the remote rewrote.
- Merge, rebase, pull, reset, cherry-pick, revert, abort and continue are refused when the current branch or its commit changed after the dialog or menu opened, even if only a new commit was added. The branch being merged or rebased onto may move; its newest commit is used. As with Amend, a change in the few milliseconds between the check and the command is still possible.
- Git gets full ref names so a tag cannot stand in for a branch. A side effect is that conflict markers read `>>>>>>> refs/heads/feat` instead of `feat`.
- Local branches are deleted with `git update-ref -d` at the commit that was checked, after making sure no worktree has the branch checked out, is rebasing it or is bisecting from it. If the branch or HEAD changed in a way that matters, the dialog opens again. Remote branches are deleted with a lease on the last fetched commit.
- "Bring changes along" with conflicts counts as a finished checkout: Changes opens and a message that stays until dismissed offers "Show stash" for the copy Git keeps. The stash is not dropped automatically.
- "Stash and check out" puts the changes back, including what was staged, when the checkout fails. With nothing to stash it simply checks out.
- Conflict messages of merges, rebases, pulls, cherry-picks and reverts disappear after 5 s because the banner explains them. Stash and checkout conflicts have no banner, so their messages stay.
- The status bar shows the oldest running action (it was the newest) with a cancel button next to it. Cancelling stops Git and everything it started, including hooks. A cancelled command can leave `index.lock` behind; the message names the file but GitRooter never deletes it, because another program may own it.
- On Windows the processes are stopped through a job object, since `taskkill /T` misses programs started by shell hooks. This is the project's first `unsafe` code (three Windows calls in `process_tree.rs`) and uses `windows-sys` directly, which was already in the dependency tree. Alternative: a wrapper crate such as `win32job`.
- Closing a window drops its queued actions and stops its running fetch, pull or push. A local command that is already running may finish, because stopping it could leave a lock or a half-written working copy. On quitting GitRooter waits up to 8 s for it, then exits and lets Git finish alone.
- A fetch, pull or push started by the user stops an automatic fetch that is running instead of waiting for it. Automatic fetches never ask for credentials (`GCM_INTERACTIVE=never`, no askpass, no SSH prompts), so remotes that need a prompt fail there and work with a manual fetch.
- "Commit and push" waits behind a push that is already running and pushes the branch the commit was made on, even if another branch is checked out by then.
- A push URL that is set explicitly but equals the fetch URL shows as "no separate push URL" and is removed when the remote is saved.
- Relative times use one set of steps everywhere: minutes, hours, "yesterday", days up to two weeks, weeks up to two months, months, years. Worktree rows and the sidebar show the short form (`5m`, `3d`, `2w`), which no longer counts seconds. The launcher no longer says "last week", "last month" or "last year".

## History view

- The first page holds 500 commits; later pages hold 500 or a quarter of what is already loaded, whichever is larger. `LogReader` in `gitrooter-git` keeps the walk and lane layout between pages, so a page after 90,000 commits takes about 2 ms instead of 213 ms. After 30 seconds without a new page the walk is dropped, because it uses memory and on Windows keeps Git from replacing a commit-graph file; the next page then walks to its place once (about 210 ms at 90,000 commits).
- A new search, another scope, a ref change and closing the window stop the running walk. Search results appear as they are found; the count shows "+" until the search has ended.
- A refresh after a ref change reloads as many commits as are loaded, in one walk, and keeps the selected commit by id; it is skipped when branches, tags and HEAD are unchanged. Reading 10,000 commits again takes about 40 ms in the background, so loading only the new ones was left out.
- Lane geometry is computed in Rust in pixels from the view's lane width and row height, because Slint keeps a path's aspect ratio when it maps the viewbox. Each row draws the lower half of its own edges and the upper half of the previous row's edges, grouped into one `Path` per lane colour.
- "Show remote branches" off walks only local branches, tags and a detached HEAD, and hides remote pills. A row shows at most three pills plus a "+N" count; the details pane lists every ref.
- The "Uncommitted changes" row is shown for All branches and Current branch without a search, joined to the HEAD lane when HEAD is the newest commit shown.
- Search waits 250 ms after typing; while searching the graph is a single lane, as `log` lays out filtered results linearly.
- The details pane opens below the list by default and can move to the right; its splitter sizes and the column widths are saved in window state (`history-*` keys in `splitter_positions`). Whether it is shown and where is saved in `view_choices`.
- The diff in the details pane shows one file at a time (selected in the changed-files list), starts from the `default_diff_context` and `diff_ignore_whitespace` settings, and saves unified/split and wrap in `view_choices`. Line selection stays on so lines can be copied; there are no hunk actions.
- Clicking a parent outside the loaded pages keeps loading pages until it is found.
- Context menus use short labels ("Reset branch here: Soft") because the shared menu does not grow with its text. Push on a tag pushes to the remote of the current upstream, then `origin`, then the first remote; deleting a tag deletes only the local tag; Push is disabled on remote branch pills.
- Double-clicking a remote branch pill checks out the local branch of the same name, or creates one tracking it.
- Create branch here and Create tag here open the shared dialogs with the commit filled in.
- Copying the SHA or subject uses a hidden `TextInput`, like the diff viewer.
- Input during verification was sent as posted window messages (clicks, arrow keys, End, right-click), since computer use was not available for the app.

## Stashes, tags and remotes

- Stashes are a screen of their own. Popping a stash or creating a branch from it switches to Changes; dropping one selects the next.
- The stash diff is the stash commit against its first parent, followed by the files of its untracked parent as added files. It uses the default context and has no context or whitespace options.
- A shown stash, and one waiting in a confirmation or the branch dialog, is followed by its commit id when other programs push or drop stashes, so index changes do not matter. "Stash list changed" is only reported when it is gone or moves between the check and the command.
- The `git` command runs with `--literal-pathspecs`, which makes `git stash push` without paths leave untracked files behind and fail with `--keep-index`. Those calls pass `--no-literal-pathspecs`; calls with paths stay literal.
- `remotes()` and `branches()` reopen the repository on every call because an open gix repository keeps the configuration from when it was opened, so added remotes and changed upstreams never appeared.
- Tags sort by tagger date, or commit date for lightweight tags. Choosing a tag switches History to All branches and clears its search when the commit is not in the list shown.
- Push and Delete from remote have one menu entry per remote instead of a submenu, since the shared menu has none. A repository with many remotes gets a long menu.
- The tag dialog takes any revision for the commit. Push after creating runs as a second action, so a failed push keeps the new tag and reports only the push.
- History's Create tag opens the same dialog with the commit filled in.
- Edit URL and Rename open the same dialog with a different field focused. A push URL equal to the fetch URL counts as no separate push URL.
- Invalid names are explained under the field as well as in the usual error toast.
- Branches, Remotes and Tags headings in the Branches screen have a "+" button for their create action, shown on hover and while it has keyboard focus, besides the right-click menu. Alternative: always show it.
- Drop, tag deletion and remote removal go through the shell's confirmation, which honours `confirm_destructive`.

## Branch and sync

- Fetch, Pull and Push open their dialog on a plain click, with the default action on the focused primary button, so click then Enter does what one click did before. Alternative: a split button with the default action on the main part.
- A checkout is tried first; the "Uncommitted changes" dialog only appears when Git refuses because files would be overwritten. Changes that do not collide travel along silently, as with `git switch`. Alternative: ask whenever the working copy is dirty.
- "Stash and check out" includes untracked files and does not apply the stash afterwards. "Bring changes along" uses `git switch --merge`, so overlapping edits become conflicts. "Discard changes" uses `--discard-changes`, keeps untracked files that are not in the way, and asks for confirmation.
- Branch names are checked while typing by a Rust version of the `git check-ref-format` rules. Names Git accepts but that are unusable are also rejected: `@`, `HEAD` and the other pseudo refs (`ORIG_HEAD`, `FETCH_HEAD`, ...), full commit ids, existing names and names inside an existing branch (`main/x`).
- The start point of a new branch offers the current HEAD, the branch or commit the dialog was opened for, the branch selected in the Branches screen and the commit selected in History, not every ref.
- Checking out a remote branch by double-click switches to the local branch of the same name if there is one, otherwise it creates a tracking branch without asking. "Check out as new branch…" opens the dialog.
- A branch checked out in another worktree offers "Show worktree" in its menu instead of "Check out"; trying to check it out shows a toast with the same action rather than a tooltip on the row.
- "Delete branch" counts a branch as safe when its commits are in the current HEAD or, if only the local branch is deleted, in its upstream. Otherwise "Delete it anyway" must be ticked. The dialog is the confirmation, so it is shown even when `confirm_destructive` is off.
- Deleting or renaming the remote branch too is only offered when the upstream has the same name as the local branch, so a feature branch tracking `origin/main` never offers to delete `origin/main`.
- Renaming on the remote fetches first and stops if the old remote branch has commits the local branch does not have, then pushes the new name, tracks it and deletes the old one. If that part fails the local rename stays.
- "Push all tags" uses `--tags` (lightweight tags too) instead of `--follow-tags`.
- Pull preselects the upstream, then the branch with the same name; if there is neither, a branch must be chosen.
- A merge or rebase that stops on conflicts closes its dialog and opens Changes with the conflict banner. One that finishes but cannot put back changes Git had stashed (`merge.autoStash`, `rebase.autoStash`) opens Changes too, with a message that the stash is kept.
- An unfinished `git am` is shown as a patch series with Continue, Skip and Abort, like a rebase. GitRooter cannot start one.
- When Git has finished but a program started by a hook still holds its output, the rest is read for half a second of silence, at most five seconds.
- The sync dialogs close when the action starts; progress is in the status bar and the toolbar button.
- Cherry-picking or reverting a merge always uses its first parent. A dialog names that parent first, also when `confirm_destructive` is off. Choosing another parent needs a terminal.
- When a cherry-pick or revert has nothing left to change, the operation stays open and the banner offers Skip, as it does for every rebase, cherry-pick and revert. Skipping asks first, because it drops the resolution of that commit. Committing an empty cherry-pick needs a terminal.
- When Git has no name and email, a dialog asks for them and saves them to the global Git configuration. The action is not repeated on its own; it has to be chosen again. Cherry-pick, revert and rebase check this before they start, because Git would stop halfway through.
- A name and email for one repository only have to be set in a terminal.

## End-to-end QA

Decisions made while fixing the QA findings:

- The Recent sort treats every worktree active in the last five minutes as equally recent and sorts those by name, so rows stay put while agents work.
- When the diff pane is narrow, context lines, ignore whitespace and wrap move into one options menu.
- When the history list is narrow, the commit, author and date columns are hidden in that order so the description stays readable.
- The graph column grows with the number of lanes, up to 12, until its width is changed by hand.
- Mark resolved asks for confirmation when the file still has conflict markers.
- Moved or deleted worktree folders are noticed within 15 seconds while the Worktrees tab is open.

- Names with numbers sort by value (task-2 before task-10) in the sidebar, branch pickers and worktree list.
- A push rejected because the remote is ahead offers Pull and Force push. Force push fetches first, then opens the Push dialog with the number of commits it would drop.
- When an action succeeds, earlier error messages of the same action are removed.
- Worktree rows have two lines: name and time, then branch, distance to the base branch and change counts. The counts use the same icons as the Changes view. The full path and the counts in words are in the tooltip.
- An external diff or merge tool only starts when one is configured and has its own window. Without this check Git falls back to vim in a hidden window that never closes. Merge tools leave no `.orig` file unless `mergetool.keepBackup` is set.
- New repositories use `init.defaultBranch` when Git has one, otherwise `main`.

Known gaps:

- Not tested: the default renderer on a real screen, signing in with a real GitHub token, Linux and macOS.

## Conflict view

- Selecting a conflicted file in Changes shows its conflicts with both sides. Each one takes ours, theirs, both or an edited text. Nothing is written before "Save and mark resolved", and nothing at all if the file changed on disk meanwhile.
- The markers in the working file decide what is a conflict, so a file edited in another program shows what is left. Files over 5 MB, binary files and files without markers keep the buttons for the whole file. So does a file where a line such as `=======` makes it unclear where one side ends and Git's stored versions do not settle it.
- Choices live in memory. Closing the window drops the ones that were not saved; the file still has its markers then.
- The lines both sides started from come from the markers or from `git merge-file --diff3`. They are hidden until asked for.
- Two sides with the same number of lines have their differing parts marked. Otherwise lines are not matched up.
- Conflicts in other worktrees are resolved in that worktree's own window; the Worktrees tab stays view only.
- Marker sizes other than seven, set with `conflict-marker-size`, are not recognised.
- A saved resolution cannot be undone in the app. `git checkout -m -- <file>` brings the conflict back until the merge is finished.

## File history and blame

- A file opens from the clock button in any diff's file header, or from the file menu in Changes. It covers the main area like a stash; Back, Escape or an entry of the rail leaves it.
- From History the file opens at the selected commit; from Changes, Worktrees and stashes it opens as the working copy, in the worktree's own folder for Worktrees.
- History follows renames through `git log --follow` and loads 200 commits first. Commits that only change the file while merging are not listed.
- Clicking a commit in blame shows it in the file's history. "Blame before this commit" opens the version before it at the same scroll position, and Back returns.
- Blame of the working copy reloads when its worktree's files, index or refs change. One blame runs at a time and nothing is cancelled when the view closes.
- Files above 20,000 lines are shown without syntax colours.

## Pull requests

- View only, for github.com remotes. Commenting, approving, merging and creating happen on GitHub.
- The diff is made by Git from commits fetched by id, so it can differ from GitHub's in how renames are detected. Fetched commits have no ref; Git removes them after about two weeks and they are fetched again when needed.
- Looking at a pull request fetches the history of its branch, which can take a while the first time for a branch far away from the local one.
- "Shared files" compares all files of the selected pull request with the first 100 files of the loaded ones. "Compare with all open pull requests" loads the rest, up to 500. At most five are shown.
- Lists load 25 at a time, and the first two steps follow each other, so something shows sooner.
- A branch belongs to a pull request by owner and branch name. A branch that tracks another local branch's upstream, such as one started from `origin/main`, is matched by its own name only.
- At most 100 branches are looked up for the Local list, those with a worktree first.
- The list refreshes when the branches change, on the refresh button, and when the view or window comes back after two minutes. There is no timer, to keep requests low.
- Requested reviewers come from GitHub's REST interface because team names over GraphQL need the extra `read:org` permission.
- Descriptions and comments are shown as text with headings, lists, links, tables, code and common emoji codes. Images are shown as links.
- While GitHub is still working out whether a pull request can merge, the details are asked for once more after four seconds.
- A request to GitHub is given up after 60 seconds.
- Fetching commits for a diff does not wait for or block Fetch, Pull and Push. Its progress is shown above the diff.
- SSH host aliases, such as `git@github-work:owner/name`, are not recognised as GitHub.

## Keyboard and screen readers

- The tree in Branches is one tab stop with its own cursor. Moving to a branch shows its commits. Enter checks it out, like a double-click. Alternative: only select it.
- Opening a tab puts the focus into its list where there is one (History, Changes). The arrow keys of Worktrees and Pull requests work from anywhere in the tab that does not use them itself.
- Tab wraps inside an open dialog. A caption next to a field is hidden from screen readers because the field carries the same name.
- Messages without a button disappear after 8 seconds, those with one after 20. Errors and warnings stay until they are closed.
- In a narrow window toolbar buttons lose their text and in a low one the rail does; both keep a tooltip. The file list of a diff is hidden so the diff keeps its buttons.
- Enter in a diff starts picking lines; until then the arrow keys scroll. Side by side, the keyboard picks both sides of a row; picking one side needs the mouse.
- A folder in the Changes tree can be staged or unstaged with Space, but Delete does nothing on it. The diff keeps showing the last file.
- Screen readers are told which row of a list is current through `accessible-delegate-focus`. Windows reports the right row; it has not been tried with a real screen reader.

## Structure

- The six diff panes share one Slint global (`DiffPanes`) indexed by pane; `diff_panes.rs` binds its callbacks once and passes what a screen has to react to through `RepositoryView::on_diff`.
- "Open file" in a diff opens the worktree's file in Worktrees and the file in the working copy for a stash.
- Files in `windows/repository` stay below about 600 lines before their tests; larger views are split into child modules that extend the view's own type.
- `tests/windows` drives real windows without a screen through `i-slint-backend-testing`. That crate is not covered by Slint's version guarantees, so `slint` and the test crate are pinned to the same exact version. Each scenario runs in its own process because Slint allows one event loop per process.
- The window tests need Slint's debug info, which `build.rs` turns on for debug builds only.

## Remaining technical debt

- The branch, tag, remote, sync and sidebar dialogs are still methods of `RepositoryController`, so they can only be tested in a whole window. The six views are not: they work with a `Workspace` and ask for anything outside themselves with a `Command`, which `view_tests.rs` uses to run them on their own.
