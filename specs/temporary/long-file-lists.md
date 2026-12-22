# Temporary — Long file lists

Delete this file once the work is merged.

## Problem

Staging, unstaging or discarding many files passes every path on the command line. Windows allows about 32,000 characters, so roughly 450 files with long paths fail with "The filename or extension is too long".

## Solution

- `git add`, `git reset` and `git checkout` read the paths from standard input (`--pathspec-from-file=- --pathspec-file-nul`), whatever their number.
- `git ls-files`, `git diff` and `git clean` have no such option. They run in groups whose paths stay below 16,000 characters.
- Nothing else changes: the same order, the same errors, the same waiting for `index.lock`.

## Tests

- Stage, unstage and discard 1,000 files with long paths, tracked and untracked.
- Grouping: every path appears once and in order; one very long path is a group of its own.
