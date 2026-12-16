# GitRooter

A fast, cross-platform desktop Git client built for working with many parallel agent sessions in Git worktrees. It covers the everyday features of classic Git GUIs, signs in to GitHub, and shows every worktree of a repository with its branch, status and diff, updating live.

## Prerequisites

- Rust via [rustup](https://rustup.rs) (the pinned version in `rust-toolchain.toml` installs automatically)
- Git 2.40 or newer on `PATH`
- Platform build tools:
  - Windows: Visual Studio Build Tools with the "Desktop development with C++" workload
  - macOS: Xcode Command Line Tools
  - Linux: a C toolchain, `pkg-config`, and the development packages for fontconfig, libxkbcommon, Wayland/X11 and D-Bus

## Run

```
cargo run -p gitrooter-app
```

## GitHub sign-in

Sign-in uses the GitHub OAuth device flow. Build with the environment variable `GITROOTER_GITHUB_CLIENT_ID` set to the client ID of a GitHub OAuth App that has device flow enabled.

## License

MIT. The UI is built with [Slint](https://slint.dev) under the Slint Royalty-free License.
