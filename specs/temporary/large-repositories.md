# Temporary — Large repositories

Delete this file once the work is merged.

## Goal

Reading and searching history stays fast in repositories with 100,000 commits and more: a page deep in the list costs about the same as the first one, a search shows what it finds right away, and work nobody waits for stops.

## Before

- Every page walks from the branch tips again and lays out all lanes again.
- A new search only makes the old result ignored. The old walk runs to its end.
- A search shows nothing until 500 matches are found or the history ends.

## Approach

`Repository::read_log` returns a `LogReader` that keeps its walk and its lane layout between pages. The History view owns one reader. It hands the reader to the background task that reads a page and gets it back with the result.

- **Order:** as before. Date order with a commit-graph file, commit time without one. When the layout meets a parent that was already drawn, the reader starts again in date order, skips what it already returned, and stays in date order.
- **Page boundary:** the reader looks one commit ahead to know the edges of the last row and `has_more`. That commit is kept and becomes the first row of the next page.
- **Cancelling:** `read` takes a `CancelFlag` and checks it for every commit and every object it loads. The second check matters for date order without a commit-graph, which explores the whole history before the first row. A stopped read returns `Error::Cancelled`.
- **Results in parts:** while searching, `read` reports the first match at once and later ones every 100 ms. A match is reported before the next one is known, so the next part carries the line that joins them.
- **Releasing:** the walk is dropped when the history ends, when a newer one starts, when the window closes, and after 30 seconds without a new page. On Windows an open walk would otherwise keep Git from replacing a commit-graph file. A released reader remembers its start commits, order and position. The next page walks to that position once and goes on from there.

## API

```rust
pub fn read_log(&self, query: &LogQuery) -> Result<LogReader>;

impl LogReader {
    pub fn read(&mut self, limit: usize, cancel: &CancelFlag, report: impl FnMut(LogPart)) -> Result<bool>;
    pub fn release(&mut self);
}

pub struct LogPart {
    pub previous_edges: Option<Vec<GraphEdge>>,
    pub rows: Vec<GraphRow>,
}
```

`read` returns whether there is more. `previous_edges` belongs to the last row of the part before. After an error the reader stands where it stood before that `read`. `Repository::log` stays for reading one page and uses the same reader.

## App

- Starting a new first page (search, scope, remote branches, ref change) cancels the running read. Closing the window does too.
- The first part of a new search replaces the list and later parts are added below. The count shows a "+" until the search has ended. The selected commit is only given up when the search has ended without it.
- A reload after a ref change still replaces the list in one step, so the first visible commit keeps its place.

## Reload after a ref change

Left as it is. Reading 10,000 loaded commits again takes about 40 ms in the background, and all 100,000 less than half a second, so loading only what is new is not worth its complexity.

## Limits

- No commit-graph file is written. An existing one is used as before.
- Ref names on rows are read once per reader. A ref change starts a new one.
- When clock skew is first noticed on a later page, the pages before it keep their order, as before.
- A search still reads every commit. Rare words take as long as the whole history does.

## Numbers

`tests/git_read/performance.rs` builds 100,000 commits with 10,000 merges and measures a release build (median of five):

```
cargo test --release -p gitrooter-git --test git_read -- --ignored --nocapture
```

| | Before | After |
|---|---|---|
| First page of 500 | 2.9 ms | 3.0 ms |
| Page after 90,000 commits | 213 ms | 1.9 ms |
| The same page after a release | 213 ms | 208 ms |
| Common search, first match shown | 28 ms | 1.6 ms |
| Common search, 500 matches | 28 ms | 28 ms |
| Rare search, first match shown | 266 ms | 1.3 ms |
| Rare search, whole history | 266 ms | 269 ms |
| Reload of 10,000 | 34 ms | 35 ms |
| Everything, 100,000 rows | 360 ms | 360 ms |

With a commit-graph file the deep page went from 65 ms to 2.0 ms. With clock skew and no commit-graph file it went from 873 ms to 2.1 ms; the first page still takes about 440 ms there, because the whole history has to be explored once.

The newest rare match is near the tip in this repository. A match further back appears when the walk gets there, which is after 266 ms at most.

The benchmark also prints a fingerprint of all 100,000 rows with their lanes. It is the same before and after in all three repositories.

## Tests

- Git: pages of a reader equal pages read one by one from the start and a full walk, with merges, with a commit-graph, with clock skew, in a shallow clone and after `release`; a cancelled read stops, also before the first row of a date-ordered walk, and can be repeated; a search reports a match before the walk ends.
- Window: scrolling loads every page once, a search shows its matches and a newer search replaces them.
