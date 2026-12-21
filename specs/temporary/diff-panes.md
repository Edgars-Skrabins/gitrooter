# Temporary — One diff pane for every screen

Delete this file once the work is merged.

## Problem

History, Changes, Worktrees and Stashes each declare about 25 `diff-*` properties and callbacks in their own Slint global, pass them one by one to `DiffViewer`, and bind the same callbacks in Rust. A change to the diff view has to be made four times. It already went wrong once: "Open file" in the diff does nothing in Worktrees and Stashes, because nobody connected it there.

## Solution

One global holds the state of all four panes, indexed by pane. Every callback names its pane.

```slint
export enum DiffPaneId { history, changes, worktrees, stash }

export struct DiffPaneData {
    rows, files, additions, deletions, max-columns, gutter-digits,
    selected-lines, loading, empty-title, empty-message, hunk-actions,
    side-by-side, wrap, context-lines, ignore-whitespace,
    scroll-x, scroll-y, scroll-serial
}

export global DiffPanes {
    in property <[DiffPaneData]> panes;
    callback layout-toggled(pane: DiffPaneId, side-by-side: bool);
    ...
}

export component DiffPane inherits DiffViewer {
    in property <DiffPaneId> pane;
}
```

A screen writes `DiffPane { pane: DiffPaneId.history; show-file-list: false; }` and nothing else about the diff, apart from its own `show-*` options.

In Rust, `DiffPane` owns the `DiffViewController`, its row in the `panes` model, the scroll position and the saved choices:

| Method | Does |
| --- | --- |
| `show(diff)` | sets the diff and its totals, stops loading |
| `clear()` | empties the diff, its totals and selection |
| `set_loading`, `set_empty`, `set_hunk_actions` | update the row |
| `scroll`, `scroll_to` | read and move the scroll position |
| `context_lines`, `ignore_whitespace` | current options |

`DiffPanes::bind` connects the callbacks once. It handles layout, wrap, collapsing, selection, copying and colouring itself, and saves layout and wrap under `<pane>-split` and `<pane>-wrap` (the keys already in use). What a screen has to react to goes to the new `RepositoryView::on_diff` method:

```rust
pub enum DiffEvent {
    SelectionChanged,
    OptionsChanged,
    OpenFile(usize),
    HunkAction { id: String, hunk: HunkRef },
}
```

## Alternatives rejected

- **One pane whose contents are swapped when the tab changes.** Fewer properties, but the old view can write its scroll position into the new view's state while it is being torn down.
- **A Rust macro over the four globals.** Removes the Rust copies and keeps the Slint ones.

## Behaviour that changes

"Open file" works in Worktrees (the worktree's file) and in Stashes (the file in the working copy). Everything else stays as it is.

## Done when

- No `diff-rows`, `diff-additions` and so on remain in the four view globals.
- Each `DiffViewer` callback is bound in exactly one place.
- The window tests in `tests/windows/diffs.rs` pass unchanged.
