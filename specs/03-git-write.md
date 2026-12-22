# 03 — Git write layer

Crate: `gitrooter-git`

## Goal

Every state-changing Git operation the app offers, run through the `git` executable via the `GitCli` from spec 02, with structured results and errors.

## Operations

| Area | Functions |
|---|---|
| Staging | `stage_paths`, `unstage_paths`, `stage_all`, `unstage_all`, `stage_patch(patch: &str)`, `unstage_patch(patch: &str)` (line and hunk staging via `git apply --cached`) |
| Discard | `discard_paths` (tracked: restore; untracked: delete), `discard_patch` |
| Commit | `commit(message, amend: bool, sign_off: bool)` |
| Branches | `create_branch(name, start_point, checkout)`, `checkout_branch`, `checkout_commit` (detached), `rename_branch`, `delete_branch(force)`, `set_upstream` |
| Remote branches | `checkout_remote_branch` (creates tracking branch), `delete_remote_branch` |
| Sync | `fetch(remote or all, prune)`, `pull(rebase: bool)`, `push(remote, branch, set_upstream, force_with_lease)` |
| Integrate | `merge(branch, no_ff)`, `rebase(onto)`, `cherry_pick(commits)`, `revert(commit)`, `abort_operation`, `continue_operation` |
| Reset | `reset(commit, mode: Soft/Mixed/Hard)` |
| Stash | `stash_push(message, include_untracked, paths)`, `stash_apply(index)`, `stash_pop(index)`, `stash_drop(index)` |
| Tags | `create_tag(name, commit, message: Option)`, `delete_tag`, `push_tag`, `delete_remote_tag` |
| Remotes | `add_remote`, `rename_remote`, `remove_remote`, `set_remote_url` |
| Conflicts | `resolve_with(path, Ours/Theirs)`, `mark_resolved(path)` |
| Clone / init | `clone(url, dest, progress: impl FnMut(Progress))`, `init(path)` |

## Behaviour

- Network operations (`fetch`, `pull`, `push`, `clone`) stream progress parsed from `--progress` stderr into `Progress { phase, percent, message }` callbacks.
- Credentials for HTTPS GitHub remotes come from a credential callback: the caller passes an optional `HttpsCredential { username, host }`. Git asks a one-shot `GIT_ASKPASS` helper (the app binary invoked with a hidden `--askpass` argument), which reads the token from the keychain when Git asks for the password of that host. The token is never written to disk, the command line or the environment.
- Destructive operations take explicit parameters; nothing here prompts.
- Every failure maps to a typed error: `NotARepository`, `Conflict { paths }`, `UncommittedChanges`, `AuthenticationFailed`, `Rejected { reason }`, `NothingToCommit`, `GitFailed { args, code, stderr }`.

## Tests

Integration tests on temporary repositories cover each operation, conflicts during merge, rebase and cherry-pick with abort and continue, partial staging of a single line, and push/fetch against a local bare remote.

## Acceptance criteria

- Every function in the table exists, is tested, and returns typed errors.
- No operation writes credentials to disk or shows a console window on Windows.
