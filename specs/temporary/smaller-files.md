# Temporary — Smaller files and functions

Delete this file once the work is merged.

## Problem

`launcher.rs`, `branches.rs`, `repository.rs` and `stashes.rs` have about 550 lines each, and `wire_repositories` in the launcher is 121 lines long and mixes the repository list with cloning.

## Solution

Move code without changing behaviour:

- `launcher.rs`: the wiring of the list, of cloning, of GitHub and of the settings into a file each.
- `repository.rs`: reloading and showing the overview into their own files.
- `branches.rs` and `stashes.rs`: the dialogs apart from the actions.

## Tests

The existing ones.
