# 00 — Architecture and scaffold

## Goal

A Cargo workspace that builds and runs an empty Slint window on Windows, Linux and macOS, with the crate layout, conventions and tooling every later spec builds on.

## Repository layout

```
GitRooter/
  Cargo.toml                 workspace manifest, shared dependency versions
  Cargo.lock
  rust-toolchain.toml        pinned stable toolchain, components rustfmt + clippy
  LICENSE                    MIT
  README.md
  .gitignore                 /target, .toolchain, *.log
  .gitattributes             * text=auto eol=lf, *.slint text
  docs/
    feature-research.md
  specs/
  crates/
    gitrooter-git/           library: reading (gix) and writing (git CLI), worktrees
    gitrooter-watch/         library: file-system watching with debounce
    gitrooter-github/        library: GitHub device-flow auth and REST API
    gitrooter-store/         library: settings, repository registry, window state
    gitrooter-app/           binary: Slint UI, windows, controllers
      build.rs               slint-build compiles ui/app.slint
      ui/                    .slint files
      src/
```

## Crate responsibilities and boundaries

| Crate | Key dependencies | Must not depend on |
|---|---|---|
| gitrooter-git | gix, thiserror | slint, tokio, other gitrooter crates |
| gitrooter-watch | notify, notify-debouncer-full, ignore, thiserror | slint, other gitrooter crates |
| gitrooter-github | reqwest (rustls), serde, tokio, tokio-util, keyring, zeroize, thiserror | slint, other gitrooter crates |
| gitrooter-store | serde, serde_json, directories, uuid, chrono, thiserror | slint, other gitrooter crates |
| gitrooter-app | everything above, slint, tokio, anyhow, tracing, rfd, syntect | - |

All shared dependency versions are declared once in the workspace `[workspace.dependencies]` table and referenced with `workspace = true`.

Library crates are UI-agnostic and fully unit-testable without a display.

## Conventions

- Edition 2024. Default `rustfmt` settings. `cargo clippy --workspace --all-targets -- -D warnings` clean.
- No code comments anywhere, including doc comments.
- Libraries: one `Error` enum per crate built with `thiserror`, and `pub type Result<T> = std::result::Result<T, Error>;` in `error.rs`.
- App: `anyhow::Result` at controller boundaries; errors shown to the user as toasts or inline messages, never panics.
- Logging: `tracing` everywhere; the app installs `tracing-subscriber` writing to stderr and to a rolling file in the store's log directory.
- Modules: snake_case files, one concept per module, `mod.rs` not used (use `name.rs` + `name/` folders).
- Public types: `PascalCase` nouns (`Worktree`, `BranchRef`); functions are verbs (`list_worktrees`, `stage_paths`).
- Slint files: snake_case file names (`app_window.slint`), `PascalCase` components, `kebab-case` properties and callbacks, one exported component per file.
- Tests: unit tests in `#[cfg(test)] mod tests` at the bottom of the file; integration tests in `crates/<crate>/tests/`. Git tests create throwaway repositories in `tempfile::TempDir` by running the `git` executable.

## Threading model

- Slint owns the main thread and the event loop.
- The app starts one multi-threaded Tokio runtime at launch and keeps a handle in an `AppContext`.
- Git calls are synchronous; the app runs them with `tokio::task::spawn_blocking`.
- Results go back to the UI with `slint::invoke_from_event_loop` holding a `slint::Weak` handle to the window.
- A small `spawn_ui_task` helper in `gitrooter-app/src/tasks.rs` wraps this pattern: run work off-thread, then apply a closure on the UI thread with the upgraded window handle, dropping the result if the window is gone.

## Windows

- One event loop for the whole process; `slint::run_event_loop_until_quit()`.
- `AppContext` tracks open windows. The process quits when the launcher and all repository windows are closed.
- Each window has a controller in `gitrooter-app/src/windows/` (`launcher.rs`, `repository.rs`) that builds the Slint component, wires callbacks, and owns its state.

## Rendering

- Slint with its default features (winit backend, FemtoVG renderer, software renderer fallback, accessibility).
- Attribution: Slint royalty-free license, "Made with Slint" badge in the About dialog (spec 09).

## Scaffold deliverable

- All five crates exist and compile; libraries expose an empty `Error` enum and a `Result` alias, ready for their specs to fill in.
- `gitrooter-app` opens a 1100×720 window titled "GitRooter" showing the app name, then quits when closed.
- `cargo run -p gitrooter-app` works on Windows.
- `README.md` documents prerequisites (Rust via rustup, Git ≥ 2.40, platform build tools) and `cargo run -p gitrooter-app`.

## Acceptance criteria

- `cargo build --workspace`, `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` pass.
- Running the app shows the window; closing it exits the process with code 0.
