# 17 — Release build

## Goal

The simplest possible way to produce runnable release binaries for all three platforms.

## Scope

- `cargo build --release -p gitrooter-app` produces `gitrooter` (`gitrooter.exe` on Windows).
- Windows: release builds use the GUI subsystem (no console window) via `#![windows_subsystem = "windows"]` in release only; an application icon embedded with `winresource`.
- Release profile: `lto = "thin"`, `codegen-units = 1`, `strip = true`.
- A GitHub Actions workflow (`.github/workflows/build.yml`) builds and tests on `windows-latest`, `ubuntu-latest` and `macos-latest` on push to `develop` and `main`, and uploads the three binaries as artifacts. Linux job installs the system packages Slint and the keyring need.
- README updated with build instructions per platform and how to set `GITROOTER_GITHUB_CLIENT_ID`.

## Out of scope

Installers, code signing, notarization, auto-update.

## Acceptance criteria

- Release binary runs on Windows without a console window.
- The workflow is green on all three platforms.
