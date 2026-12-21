# Temporary — Conflict view

Delete this file once the work is merged.

## Goal

Resolve the conflicts inside a file without leaving the app, one conflict at a time, and see what each side did.

## Where it is

In Changes. Selecting a conflicted file that has conflict markers shows the conflict view instead of the diff. Files without markers (one side deleted the file, binary files, files already edited elsewhere) keep the diff and the "Use ours", "Use theirs" and "Mark resolved" buttons.

## The view

One scrolling page with the whole file. Long unchanged parts are folded and open on click.

- **Each conflict** has a header ("Conflict 1 of 3") with Take ours, Take theirs, Take both and Edit. Below it the two sides next to each other, or one above the other in a narrow window.
- **After a choice** only the chosen lines are shown, with Edit and Change. "Change" brings both sides back.
- **Edit** opens the lines in a text box, filled with the current choice or with both sides. Done keeps the text, Cancel drops it.
- **Bar above the page:** how many are left, previous and next, Show original, and Save and mark resolved.
- **Show original** adds the lines both sides started from.

## Rules

- Nothing is written before "Save and mark resolved". It is available once every conflict has a choice.
- If the file changed on disk since it was read, nothing is written and the view reloads.
- Choices are kept while the window is open, also when another file is selected. When the file changes on disk, choices stay for the conflicts that are still the same.
- "Mark resolved" anywhere saves the choices when all are made. Otherwise it warns about the markers, as before.
- Names of the sides come from the markers. `HEAD` becomes the name of the current branch. During a rebase a note explains that "ours" is the branch being rebased onto and "theirs" is your commit.
- Line endings follow the file.

## Git layer

```rust
pub fn conflict_file(&self, path: &str) -> Result<Option<ConflictFile>>;
pub fn resolve_conflicts(&self, file: &ConflictFile, replacements: &[Vec<u8>]) -> Result<()>;
```

The markers in the working file decide. When they do not include the original lines, these are looked up with `git merge-file --diff3` on the three versions in the index and matched by content. If that finds nothing, the conflict simply has no original.

## Tests

- Git: markers with and without original lines, CRLF, no newline at the end, broken markers, a file that changed meanwhile, original lines from the index.
- App: rows, folding, choices, carrying choices over.
- Window: resolve two conflicts in different ways, edit one, save, continue the merge.
