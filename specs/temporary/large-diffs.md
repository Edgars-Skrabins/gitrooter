# Temporary — Large diffs

Delete this file once the work is merged.

## Problem

Each file of a diff is limited to 20,000 lines and 5 MB, but a commit with thousands of files is not limited. 1.5 million changed lines took about 450 MB.

## Solution

- A diff shows at most 200,000 lines and 50 MB in total. Files after that keep their name and their counts, and say "Diff too large to display", as single large files do.
- The output of Git is read line by line instead of being collected first.

## Tests

- The files before the limit are complete; the ones after it keep path, status and counts.
- A failing command still reports its error.
- By hand: the commit from the review.
