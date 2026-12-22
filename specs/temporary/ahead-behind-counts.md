# Temporary — Ahead and behind counts

Delete this file once the work is merged.

## Problem

Listing 200 branches over 20,000 commits takes 3.5 s, because each branch walks the history alone. It repeats after every action.

## Solution

- Give the walk an object cache, so branches share what was read. Measured: 3.5 s down to 0.8 s.
- Remember the counts per pair of commits for as long as the repository is open. Commits never change, so a pair only has to be counted once.
- Shallow repositories are not remembered, because fetching more history changes their counts.
- Pairs that no branch uses any more are dropped at each listing.

## Tests

- Counts are right before and after a branch moves, and on the second listing.
- A shallow clone that is deepened shows the new counts.
- By hand: the repository from the review, first and second listing.
