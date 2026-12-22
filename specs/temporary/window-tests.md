# Temporary — Missing window tests

Delete this file once the work is merged.

## Problem

No test in a real window covers stashes, fetching, pulling, switching, creating, merging, rebasing and deleting branches, tags, remotes, amending or discarding.

## Scenarios

Each starts from the fixture repository, uses the visible controls and checks the repository with Git.

- Stash: save, apply, drop.
- Sync: fetch shows commits behind, pull brings them in, push sends one, a rejected push is explained.
- Branches: create, switch, switch with changes in the way, merge, merge with a conflict, rebase, delete an unmerged branch.
- Tags: create, delete.
- Remotes: add, edit, remove.
- Changes: amend, discard a file after confirming, keep it after cancelling.
- Damaged branch: the others are listed.
