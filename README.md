# GitRooter

A fast, cross-platform desktop Git client built for working with many parallel agent sessions in Git worktrees. It covers the everyday features of classic Git GUIs, signs in to GitHub, and shows every worktree of a repository with its branch, status and diff, updating live. It also shows GitHub pull requests with their commits, diff, reviewers and checks, and how they relate to your branches and worktrees.

## Download

Each version is on the [releases page](https://github.com/Edgars-Skrabins/gitrooter/releases) as a Windows installer and as a plain app that runs without installing. Git 2.40 or newer has to be installed. The app is not signed yet, so Windows warns you the first time you open it. On macOS and Linux, build it yourself as described below.

GitRooter looks for new versions and updates itself when you press Update. You can turn the check off in Settings.

Settings opens in every window. It offers eight themes, each with a light and a dark version, a font size from 12 to 18, five code fonts, and corners from square to round. Changed lines in a diff can have a coloured background or only coloured text, with your own colours for added and removed lines.

The installer can add GitRooter to your `PATH`. Then `gitrooter .` in a terminal opens the repository you are in, or the launcher when there is none.

## Keyboard

| Keys | What they do |
| --- | --- |
| Ctrl+1 to Ctrl+4 | Open History, Changes, Worktrees or Pull requests |
| Ctrl+F | Go to the sidebar filter, or the search in the launcher |
| Down in a search field | Go to the list below it |
| Tab, Shift+Tab | Move between lists, buttons and panes |
| Arrow keys | Move in a list, scroll a diff or conflict, open and close folders |
| Enter | Open the selected item, or check out the selected branch |
| Enter in a diff | Pick single lines: Up and Down move, with Shift they select more, Escape stops |
| Menu key or Shift+F10 | Open the menu of the selected item |
| Space | Stage or unstage the selected file or folder in Changes |
| Delete | Discard the selected file in Changes |
| Escape | Close a dialog or menu, leave a file or stash |
| Ctrl+Enter | Commit |
| Ctrl+W | Close the window |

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

The toolchain is the default MSVC host (`x86_64-pc-windows-msvc`) with Visual Studio Build Tools; nothing else is needed.

### macOS and Linux

```
cargo build --release -p gitrooter-app
```

## Signing in to remotes

Add accounts under Settings → Auth, or with "Add GitHub account" in the launcher. The default account is used for every repository on github.com.

- **Access token:** a classic token needs the `repo` scope; a fine-grained token needs read and write access to Contents, and read access to Pull requests, Issues, Checks and Commit statuses. The token is kept in the system's keychain and is only sent to github.com. It is also what lists your repositories in the launcher and shows pull requests. When a token expires, the account stays in the list and asks for a new one.
- **SSH key:** choose one of the keys in your `.ssh` folder or any other file. GitRooter remembers only where the key is, and uses that key and no other for github.com. A `core.sshCommand` of your own always comes first.

Without an account, remotes use your own Git and SSH setup, the same as in a terminal. GitRooter asks before it connects to a new server and when a key needs its passphrase. Load the key into `ssh-agent` to be asked less often.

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

`.github/workflows/build.yml` runs these on Windows and Linux for pushes to `main` and for pull requests.

### Releasing

Nothing is released by itself. On GitHub, open Actions, choose Release and Run workflow, and pick the kind of version:

- `patch` for fixes (0.1.0 to 0.1.1)
- `minor` for new features (0.1.1 to 0.2.0)
- `major` for a big step (0.2.0 to 1.0.0)

The number follows from the newest `v…` tag; the first release is 0.1.0. The workflow requires the Windows checks of the commit to have passed, builds the installer and the plain app, and publishes a release with the changes since the last one. Untick "Publish it" to only try the build; the files are then attached to the workflow run.

The version in `Cargo.toml` is only used for builds made by hand.

The application icon is drawn in `crates/gitrooter-app/assets/icon.svg`. After changing it, regenerate `icon.ico` and `icon.png`:

```
cargo run --manifest-path tools/icon-gen/Cargo.toml -- crates/gitrooter-app/assets
```

## License

MIT. The UI is built with [Slint](https://slint.dev) under the Slint Royalty-free License. The code fonts in `crates/gitrooter-app/ui/fonts` are under the SIL Open Font License.
