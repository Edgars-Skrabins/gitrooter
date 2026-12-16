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

## Known gaps

- Partial staging does not work for files with CRLF line endings (the diff parser strips `\r`).
- Staging only added lines next to an unselected removed last line without a trailing newline is rejected by `git apply`.

## Diff viewer

- Slint's generated types now come from the library too (`slint::include_modules!()` in `lib.rs`), so the diff adapter in `diff_view` can build Slint models. `main.rs` still includes its own copy, which compiles the UI twice; windows should use the types from `gitrooter_app` and `main.rs` should drop its own `include_modules!()`.
- Every diff row has the same height (`Theme.diff-row-height`, 22 px), so jumping to a file and drag selection in the gutter land on exact rows. With wrapping on, rows grow and both become approximate.
- Wrapped lines are drawn as plain text without syntax colours or changed-range marks: a row of span `Text` elements cannot wrap, and Slint 1.19's `StyledText` has no per-range background and parses markdown. Without wrapping, lines use coloured span `Text` elements.
- Tabs are expanded to 4 columns; wide characters count as one column when sizing the horizontal scroll range.
- Copying uses a hidden `TextInput` (`select-all()` and `copy()`) instead of adding a clipboard crate.
- The unified/split and wrap choices are emitted as callbacks; saving them in window state is left to the views that host the viewer.
- Highlighting a whole 20k-line diff takes about 2 s on a background thread (release build). Visible hunks go first, but colours further down can take that long to appear.
