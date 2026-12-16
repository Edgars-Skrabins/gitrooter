use std::time::{Duration, Instant};

use crate::support::TestRepo;

const WORKTREES: usize = 50;
const RELEASE_LIMIT: Duration = Duration::from_millis(50);

#[test]
#[ignore = "timing benchmark, run with cargo test --release -- --ignored"]
fn lists_fifty_worktrees_quickly() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    for index in 1..WORKTREES {
        repo.add_worktree(
            &format!("agent-{index}"),
            &["-b", &format!("agent-{index}")],
        );
    }
    let opened = repo.open();
    assert_eq!(opened.worktrees().unwrap().len(), WORKTREES);
    let mut timings: Vec<Duration> = (0..5)
        .map(|_| {
            let started = Instant::now();
            opened.worktrees().unwrap();
            started.elapsed()
        })
        .collect();
    timings.sort();
    let median = timings[timings.len() / 2];
    println!("listed {WORKTREES} worktrees in {median:?} (runs: {timings:?})");
    if !cfg!(debug_assertions) {
        assert!(median < RELEASE_LIMIT, "took {median:?}");
    }
}
