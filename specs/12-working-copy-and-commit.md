# 12 — Working copy, staging and commit

Crate: `gitrooter-app`

## Goal

See local changes, stage exactly what you want (files, hunks or single lines), and commit.

## Layout

- Left: two lists, "Unstaged" and "Staged", each with a header count, "Stage all"/"Unstage all", and a flat/tree toggle. Rows show status icon (added, modified, deleted, renamed, untracked, conflicted), file name, and folder path muted.
- Right: diff of the selected file (spec 13) in staged or unstaged mode, with per-hunk "Stage hunk"/"Unstage hunk"/"Discard hunk" buttons and line selection for "Stage lines"/"Unstage lines"/"Discard lines".
- Bottom: commit box with summary field (character counter, warning past 72), description field, "Amend last commit" toggle (pre-fills the last message), "Sign off" toggle, and "Commit" button (Ctrl/Cmd+Enter). Optional "Commit and push".

## Interaction

- Space toggles staging of the selected file; Delete discards (with confirmation).
- Context menu on a file: Stage/Unstage, Discard changes, Ignore file, Ignore extension, Open file, Show in folder, Copy path, Open in external diff tool.
- Conflicted files: section at the top with "Use ours", "Use theirs", "Mark resolved", and "Open in merge tool".
- Partial staging builds a patch from the selected hunks or lines and calls `stage_patch` / `unstage_patch` / `discard_patch`.

## Acceptance criteria

- Staging a single line produces exactly that change in the index (verified by tests on the patch builder).
- The view updates live when files change on disk, keeping selection and scroll position.
- Commit with an empty summary is not possible.
