# Temporary — File history and blame

Delete this file once the work is merged.

## Goal

From any file shown in a diff, see every commit that changed it and who last changed each line, in the repository, in a linked worktree and at an older commit.

## Where it opens from

- A history button in every file header of a diff (History, Changes, Worktrees, Stashes).
- "File history" and "Blame" in the file menu of Changes, for files Git already knows.

## The file view

It covers the main area like a stash does. Choosing a Workspace entry, Back or Escape leaves it.

- Header: Back, file name and folder, "Working copy" or "At 1a2b3c4", a History / Blame switch, Open file.
- **History:** commits on the left (subject, author, time, id, "renamed from"), the file's change in that commit on the right in the shared diff pane. Renames are followed. 200 commits at first, "Show more" loads more.
- **Blame:** one row per line. The first line of each block shows id, author and age; a bar beside it is stronger the newer the commit is. The tooltip has the subject and date. Uncommitted lines say so.
  - Click: that commit in the file's history.
  - Menu: Show in file history, Show in History, Blame before this commit, Copy SHA.
- "Blame before this commit" opens the parent's version of the file. Back returns to the version before.

## Git layer

```rust
pub fn file_history(&self, folder: &Path, revision: Option<&CommitId>, path: &str, limit: usize) -> Result<FileHistory>;
pub fn blame(&self, folder: &Path, revision: Option<&CommitId>, path: &str) -> Result<Blame>;
```

`git log --follow --name-status -z` and `git blame --porcelain`, run in `folder` so a linked worktree gives its own answer. Without a revision, history starts at that folder's HEAD and blame includes uncommitted lines.

`DiffRequest` gets `original_path`, so the diff of a renaming commit shows the change instead of a new file. The History details use it too, which removes a known gap.

## App

- `repository/files.rs` with `FilesView`, split into `bindings`, `history`, `blame`, `blame_rows`.
- A fifth `DiffPaneId::file`; `DiffEvent::ShowHistory(file)` carries the button press to the screen that owns the pane.
- Code colouring uses the existing `Highlighter`, off the UI thread, after the plain text is shown. The coloured text part of `DiffCell` becomes a component both use.

## Live updates

Only for the working copy. File changes in that folder reload the blame, ref changes reload both. At most one blame runs at a time; changes meanwhile cause one more run. Scroll position and selected commit stay.

## Limits

Binary files show a message. Files over 20,000 lines are not coloured. Files changed only while resolving a merge do not list that merge, because Git leaves it out when following renames.

## Tests

- Git: renames are followed with both names, a start revision, the limit, a linked worktree, uncommitted lines, the previous version of a line, CRLF.
- Window: open from the diff, switch to blame, jump from a line to its commit, blame before a commit and back, Escape returns to the screen it came from.
