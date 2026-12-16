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

- Partial staging does not work for files with CRLF line endings (the diff parser strips `\r`).
- Staging only added lines next to an unselected removed last line without a trailing newline is rejected by `git apply`.
