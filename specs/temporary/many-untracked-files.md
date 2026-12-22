# Temporary — Many untracked files

Delete this file once the work is merged.

## Problem

All untracked files are listed. Git needs 0.06 s for 30,000 of them, so reading is not the problem. The window adds the rows one at a time.

## Solution

- Measure the window with 30,000 files first.
- Replace the whole list at once when many rows were added or removed; keep updating single rows otherwise, so the scroll position stays.
- No limit on the number of files: hiding some would make "Stage all" surprising.

## Tests

- Rows are right after small and large changes, with one notification for a large change.
