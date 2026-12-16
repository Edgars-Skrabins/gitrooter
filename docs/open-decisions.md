# Open decisions

Questions and choices collected while building, for the owner to settle. Each entry says what was done in the meantime.

## Toolchain

- The build currently uses a temporary no-admin toolchain (Rust `x86_64-pc-windows-gnullvm` with llvm-mingw). Switch to MSVC Build Tools when at the PC.

## GitHub

- OAuth App client ID not registered yet; sign-in shows a "not configured" message until `GITROOTER_GITHUB_CLIENT_ID` is set at build time.
- Private `gitrooter` repository on GitHub not created yet; everything is local on `main`.
- `search_repositories` searches all of GitHub; the launcher filters the user's own list locally instead.

## Performance targets missed

- Listing 50 worktrees takes about 64–71 ms on Windows against a 50 ms target; nearly all of it is the `git worktree list` process. Meeting it means reading worktrees with gix instead of the CLI.
- Under continuous file changes the watcher's 2 s maximum wait can delay an update past the worktrees tab's 1 s target.

## Design system

- Fonts are system fonts (Segoe UI / Consolas on Windows) until Inter and JetBrains Mono are bundled.
- No Slint UI tests: they would need the `i-slint-backend-testing` crate as a dev-dependency.

## App foundation

- Focusing an already open window and watching window moves and resizes use Slint's `unstable-winit-030` feature. The alternative is platform code through raw window handles, or polling the window geometry.
- Opening a repository window, including `gitrooter <path>`, adds the repository to the registry and marks it opened. The alternative is opening unregistered repositories without saving them.
- Repository window position is saved in physical screen pixels and size in logical pixels; positions on a disconnected monitor are not corrected yet.
- If Git cannot be found the app logs the error and exits; there is no startup error window yet.
- Log files rotate daily and the last 14 are kept; the default level is `info`, overridable with `RUST_LOG`.
- Slint code is compiled into the `gitrooter-app` library (`slint::include_modules!` in `lib.rs`) so windows, controllers and `AppContext` are a public API; the binary only parses arguments and starts the event loop.
- `spawn_ui_task` hands results back with `slint::invoke_from_event_loop` as spec 00 says, so the apply closure must be `Send`. The alternative is `slint::spawn_local`, which would allow closures that capture `Rc` state.
- A changed `git_executable` setting takes effect on the next start.

## Known gaps

- Staging only added lines next to an unselected removed last line without a trailing newline is rejected by `git apply`.

## Git credentials

- The GitHub token still reaches the askpass helper through the `GITROOTER_ASKPASS_TOKEN` environment variable of the git process (as the spec asks). Every child git spawns, including repository hooks (`pre-push`, `post-checkout`, ...) and filters, inherits it and could read it. Alternatives: a short-lived local pipe/socket the helper reads from, or a git credential helper protocol on stdin. `HttpsCredential` now zeroizes its token on drop, but the copy in the child environment is outside our control.

## Worktree diffs

- The temporary index for worktree diffs now lives in the worktree's own git dir as `gitrooter-index-<random>.lock`, created with `create_new` and always removed. The `.lock` suffix is deliberate: the file watcher already ignores `*.lock` entries, so the temporary file does not trigger a worktree refresh. Alternative: teach `gitrooter-watch` to ignore a dedicated name.

## Commit graph

- Without a commit-graph file the log walks by commit time and only switches to topological (date) order when the lane layout meets a parent that was already drawn (clock skew). Pages are laid out independently, so in a skewed repository an earlier page computed before the skew was seen can, rarely, order rows differently from a later page. Alternative: always walk in topological order, which explores the whole history before the first row when no commit-graph exists.

## Worktree pruning

- `prune_worktrees(false)` still prunes everything git considers prunable at that moment. The UI should confirm a dry-run list and then call `prune_worktrees_matching`, which removes only the confirmed entries whose folder and `gitdir` target are still missing and which are not locked.

## Diff viewer

- Slint's generated types come from the library (`slint::include_modules!()` in `lib.rs`), so the diff adapter in `diff_view` can build Slint models.
- Every diff row has the same height (`Theme.diff-row-height`, 22 px), so jumping to a file and drag selection in the gutter land on exact rows. With wrapping on, rows grow and both become approximate.
- Wrapped lines are drawn as plain text without syntax colours or changed-range marks: a row of span `Text` elements cannot wrap, and Slint 1.19's `StyledText` has no per-range background and parses markdown. Without wrapping, lines use coloured span `Text` elements.
- Tabs are expanded to 4 columns; wide characters count as one column when sizing the horizontal scroll range.
- Copying uses a hidden `TextInput` (`select-all()` and `copy()`) instead of adding a clipboard crate.
- The unified/split and wrap choices are emitted as callbacks; saving them in window state is left to the views that host the viewer.
- Highlighting a whole 20k-line diff takes about 2 s on a background thread (release build). Visible hunks go first, but colours further down can take that long to appear.
