# Temporary — Reloading only what changed

Delete this file once the work is merged.

## Problem

Staging one line reloads branches, remotes, tags, stashes and worktrees too.

## Solution

- Staging, unstaging and discarding reload only the status when they succeed.
- Everything else, and every failure, reloads everything as before.

## Tests

- After staging, only the status is loaded again; after a commit, everything is.
