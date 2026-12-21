# GitRooter

A fast, cross-platform desktop Git client built for working with many parallel agent sessions in Git worktrees. It covers the everyday features of classic Git GUIs, signs in to GitHub, and shows every worktree of a repository with its branch, status and diff, updating live. It also shows GitHub pull requests with their commits, diff, reviewers and checks, and how they relate to your branches and worktrees.

## Prerequisites

- Rust via [rustup](https://rustup.rs) (the pinned version in `rust-toolchain.toml` installs automatically)
- Git 2.40 or newer on `PATH`
- Platform build tools:
  - Windows: Visual Studio Build Tools with the "Desktop development with C++" workload (includes the Windows SDK and its `rc.exe`, used to embed the application icon)
  - macOS: Xcode Command Line Tools
  - Linux: a C toolchain, `pkg-config`, and the development packages for fontconfig, libxkbcommon, Wayland/X11, udev, libinput, gbm, libseat and D-Bus

On Debian or Ubuntu:

```
sudo apt-get install pkg-config libfontconfig1-dev libfreetype-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libx11-xcb-dev libxcb1-dev libxcursor-dev libxrandr-dev libxi-dev libgl1-mesa-dev libegl1-mesa-dev libudev-dev libinput-dev libgbm-dev libdrm-dev libseat-dev libdbus-1-dev
```

## Build

```
cargo build --release -p gitrooter-app
```

The binary is `target/release/gitrooter` (`gitrooter.exe` on Windows). Release builds on Windows use the GUI subsystem, so no console window opens, and carry the application icon.

### Windows

The normal toolchain is the default MSVC host (`x86_64-pc-windows-msvc`) with Visual Studio Build Tools; nothing else is needed.

Temporary alternative while MSVC Build Tools are not installed: the `x86_64-pc-windows-gnullvm` toolchain with [llvm-mingw](https://github.com/mstorsjo/llvm-mingw). Put llvm-mingw's `bin` folder on `PATH` and select the toolchain for the shell:

```
$env:RUSTUP_TOOLCHAIN = "1.100.1-x86_64-pc-windows-gnullvm"
$env:Path = "$env:LOCALAPPDATA\Programs\llvm-mingw\bin;" + $env:Path
cargo build --release -p gitrooter-app
```

The icon is compiled by `winresource` with `windres` and `ar` from llvm-mingw. To use other tools, set the `WINDRES` and `AR` environment variables to their paths.

### macOS and Linux

```
cargo build --release -p gitrooter-app
```

## Signing in to remotes

GitRooter uses SSH keys or a GitHub personal access token.

- **SSH:** remotes with an SSH address use your own SSH setup, the same as Git in a terminal. Connect to a server once in a terminal first (`ssh -T git@github.com`) so its identity is trusted, and load keys that have a passphrase into `ssh-agent`.
- **Access token:** choose "Sign in to GitHub" in the launcher and paste a token. A classic token needs the `repo` scope; a fine-grained token needs read and write access to Contents, and read access to Pull requests, Issues, Checks and Commit statuses. The token is kept in the system's keychain and is only sent to github.com. It is also what lists your repositories in the launcher and shows pull requests.

## Run

```
cargo run -p gitrooter-app
```

- `gitrooter` opens the launcher.
- `gitrooter <path>` opens the repository at `<path>` in its own window, falling back to the launcher if it is not a repository.
- `gitrooter --gallery` opens the design-system gallery.

Set `GITROOTER_CONFIG_DIR` to a folder to keep settings, the repository list, window state and logs there instead of the platform's config and data directories, which is useful for testing with a clean state.

## Development

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`.github/workflows/build.yml` runs these on Windows, Linux and macOS for pushes to `main` and for pull requests, then uploads the release binary for each platform as a build artifact.

The application icon is drawn in `crates/gitrooter-app/assets/icon.svg`. After changing it, regenerate `icon.ico` and `icon.png`:

```
cargo run --manifest-path tools/icon-gen/Cargo.toml -- crates/gitrooter-app/assets
```

## License

MIT. The UI is built with [Slint](https://slint.dev) under the Slint Royalty-free License.
