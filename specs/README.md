# GitRooter Specs

GitRooter is a cross-platform desktop Git client (Windows, Linux, macOS) built for people who run many parallel agent sessions in Git worktrees. It covers the everyday Git features of Sourcetree, signs in to GitHub, and adds a first-class view of every worktree of a repository, with branch, status and diff, updating live as agents change files.

## Product decisions

| Topic | Decision |
|---|---|
| UI toolkit | Slint (royalty-free license, "Made with Slint" attribution in About) |
| Language | Rust, Cargo workspace |
| Git access | `gix` for reading refs, commits and history; the `git` executable for status, diffs and every write operation |
| Providers | GitHub only for v1; other providers later |
| Auth | GitHub access token and SSH; browser sign-in later |
| Credentials | OS keychain via the `keyring` crate |
| Windows | Launcher window lists repositories; each opened repository gets its own window |
| Worktrees | Discovered automatically from `git worktree list`; view only (plus Locate… for moved and Prune for deleted ones) |
| Worktree diff | Toggle between "Uncommitted" and "Diff against [branch]" (default: the repository's main branch) |
| Live updates | File-system watching with debounce; worktree list, status and diffs refresh automatically |
| Pull requests | View only: details, commits, diff, reviewers, checks and related pull requests |
| Issues | Out of scope for v1 |
| Packaging | `cargo build --release` binaries only for v1 |
| License | MIT |

## Spec index

| # | Spec | Depends on |
|---|---|---|
| 00 | [Architecture and scaffold](00-architecture-and-scaffold.md) | - |
| 01 | [Design system](01-design-system.md) | 00, chosen design direction |
| 02 | [Git read layer](02-git-read.md) | 00 |
| 03 | [Git write layer](03-git-write.md) | 02 |
| 04 | [Worktrees core](04-worktrees-core.md) | 02 |
| 05 | [File watching and live refresh](05-file-watching.md) | 00 |
| 06 | [GitHub access token](06-github-auth.md) | 00 |
| 07 | [GitHub repositories and clone](07-github-repos-and-clone.md) | 03, 06, 08 |
| 08 | [App store: settings and repository registry](08-app-store.md) | 00 |
| 09 | [Launcher window](09-launcher-window.md) | 01, 07, 08 |
| 10 | [Repository window shell](10-repository-window-shell.md) | 01, 02, 05, 08 |
| 11 | [Commit history and graph](11-commit-history-graph.md) | 10 |
| 12 | [Working copy, staging and commit](12-working-copy-and-commit.md) | 03, 10, 13 |
| 13 | [Diff viewer](13-diff-viewer.md) | 01, 02 |
| 14 | [Worktrees tab](14-worktrees-tab.md) | 04, 05, 10, 13 |
| 15 | [Branch and sync operations UI](15-branch-and-sync-ui.md) | 03, 10, 11 |
| 16 | [Stashes, tags and remotes UI](16-stashes-tags-remotes-ui.md) | 03, 10 |
| 17 | [Release build](17-release-build.md) | all |

## Waves

Specs run three at a time in parallel, each on its own branch cut from `main`. When a wave finishes, its branches are merged into `main` and the next wave starts from there.

| Wave | Specs |
|---|---|
| 0 | 00 (scaffold, done before any wave) |
| 1 | 02, 06, 08 |
| 2 | 03, 04, 05 |
| 3 | 01, 07, 13 (data model only) |
| 4 | 09, 10, 13 (Slint component) |
| 5 | 11, 12, 14 |
| 6 | 15, 16, 17 |

## Rules for every spec

- Follow the conventions in spec 00 exactly; read existing code before writing new code.
- No code comments.
- Every crate change comes with unit or integration tests; `cargo test --workspace` and `cargo clippy --workspace -- -D warnings` must pass.
- Long-running work never blocks the UI thread.
- Commit to the spec's own branch in small, logically scoped commits with short messages. No AI attribution in commit messages.
