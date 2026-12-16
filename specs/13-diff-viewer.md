# 13 — Diff viewer

Crate: `gitrooter-app`

## Goal

One reusable, fast diff component used by history, changes and worktrees.

## Input

A `Diff` from spec 02 converted into a flat model of rows: file header, hunk header, line (kind, old number, new number, highlighted spans), binary notice, truncated notice.

## Rendering

- Unified view (default) and side-by-side view, toggled; choice saved in window state.
- Virtualised `ListView`; each line is a row with two gutter number columns, a +/- marker, and text in the mono font.
- Syntax highlighting with `syntect` (bundled default syntaxes, theme colours mapped to `Theme` tokens), computed off the UI thread; rows are drawn as a sequence of coloured `Text` spans.
- Intra-line highlighting: for paired removed/added lines, the changed character ranges get a stronger background.
- Long lines: horizontal scroll, no wrapping by default; wrap toggle.
- Multi-file diffs show a file list on the left with additions/deletions per file; clicking scrolls to the file; files collapse and expand.

## Interaction

- Line selection by click, shift-click and drag in the gutter; the selection is exposed to the parent (spec 12 uses it for line staging).
- Hunk header slots for parent-provided buttons.
- Copy selected lines; "Copy file path"; "Open file".
- Options: context lines (±), ignore whitespace.

## Acceptance criteria

- A 20k-line diff opens in under 300 ms and scrolls smoothly.
- Highlighting never blocks the UI thread; unhighlighted text shows first, colours arrive after.
- Both views render correctly in light and dark themes.
