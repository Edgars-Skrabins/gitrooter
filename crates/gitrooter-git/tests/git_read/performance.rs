use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use gitrooter_git::{CancelFlag, GraphRow, LogQuery, Repository};

use crate::generated_history::generated_history;

const COMMITS: usize = 100_000;
const PAGE: usize = 500;
const DEEP: usize = 90_000;
const SKEWED: usize = COMMITS - 100;
const RUNS: usize = 5;

#[test]
#[ignore = "timing benchmark, run with cargo test --release -- --ignored --nocapture"]
fn reads_and_searches_a_large_history() {
    let repo = generated_history(COMMITS, None);
    measure(&repo.open(), "without a commit-graph");
    repo.git(&["commit-graph", "write", "--reachable"]);
    measure(&repo.open(), "with a commit-graph");
    let skewed = generated_history(COMMITS, Some(SKEWED));
    measure(&skewed.open(), "with clock skew");
}

fn measure(repo: &Repository, title: &str) {
    println!("{title}");
    let page = |skip, limit, search: Option<&str>| {
        repo.log(&LogQuery {
            skip,
            limit,
            search: search.map(str::to_owned),
            ..LogQuery::default()
        })
        .unwrap()
        .rows
    };
    time("first page", || page(0, PAGE, None).len());
    time("page at 90,000", || page(DEEP, PAGE, None).len());
    time_next_page(repo);
    time_first_match(repo, "parser");
    time_first_match(repo, "needle");
    time("common search", || page(0, PAGE, Some("parser")).len());
    time("rare search", || page(0, PAGE, Some("needle")).len());
    time("reload of 10,000", || page(0, 10_000, None).len());
    time("everything", || page(0, COMMITS, None).len());
    println!("  fingerprint {:x}", fingerprint(&page(0, COMMITS, None)));
}

fn time_next_page(repo: &Repository) {
    let mut reader = repo.read_log(&LogQuery::default()).unwrap();
    reader.read(DEEP, &CancelFlag::new(), |_| {}).unwrap();
    let started = Instant::now();
    reader.read(PAGE, &CancelFlag::new(), |_| {}).unwrap();
    println!("  next page at 90,000: {:?}", started.elapsed());
    reader.release();
    let started = Instant::now();
    reader.read(PAGE, &CancelFlag::new(), |_| {}).unwrap();
    println!("  next page after a release: {:?}", started.elapsed());
}

fn time_first_match(repo: &Repository, search: &str) {
    let query = LogQuery {
        search: Some(search.to_owned()),
        ..LogQuery::default()
    };
    let started = Instant::now();
    let mut first = None;
    repo.read_log(&query)
        .unwrap()
        .read(PAGE, &CancelFlag::new(), |_| {
            first.get_or_insert_with(|| started.elapsed());
        })
        .unwrap();
    println!("  first match of {search}: {:?}", first.unwrap());
}

fn time(what: &str, work: impl Fn() -> usize) {
    let mut rows = 0;
    let mut timings: Vec<Duration> = (0..RUNS)
        .map(|_| {
            let started = Instant::now();
            rows = work();
            started.elapsed()
        })
        .collect();
    timings.sort();
    println!("  {what}: {:?} for {rows} rows", timings[RUNS / 2]);
}

fn fingerprint(rows: &[GraphRow]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for row in rows {
        (row.commit.id.as_str(), row.column, row.colour, &row.edges).hash(&mut hasher);
    }
    hasher.finish()
}
