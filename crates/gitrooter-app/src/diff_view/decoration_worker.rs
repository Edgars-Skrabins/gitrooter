use std::collections::VecDeque;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};

use gitrooter_git::{Diff, Hunk};

use crate::diff_view::{HighlightSpan, Highlighter, HunkDecorations, HunkRef, decorate_hunk};

static HIGHLIGHTER: LazyLock<Highlighter> = LazyLock::new(Highlighter::new);

pub fn highlight_lines(path: &str, lines: &[&str]) -> Vec<Vec<HighlightSpan>> {
    HIGHLIGHTER.highlight_lines(path, lines)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecoratedHunk {
    pub generation: u64,
    pub hunk: HunkRef,
    pub decorations: HunkDecorations,
}

#[derive(Default)]
struct Queue {
    generation: u64,
    diff: Option<Arc<Diff>>,
    pending: VecDeque<HunkRef>,
    busy: bool,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct DecorationWorker {
    shared: Arc<Shared>,
    results: Receiver<DecoratedHunk>,
}

impl Default for DecorationWorker {
    fn default() -> DecorationWorker {
        DecorationWorker::new()
    }
}

impl DecorationWorker {
    pub fn new() -> DecorationWorker {
        DecorationWorker::with_decorator(|path, hunk| decorate_hunk(&HIGHLIGHTER, path, hunk))
    }

    fn with_decorator(
        decorate: impl Fn(&str, &Hunk) -> HunkDecorations + Send + 'static,
    ) -> DecorationWorker {
        let shared = Arc::new(Shared::default());
        let (sender, results) = channel();
        let worker = Arc::clone(&shared);
        let spawned = std::thread::Builder::new()
            .name("diff-decorations".into())
            .spawn(move || run(&worker, &sender, &decorate));
        drop(spawned);
        DecorationWorker { shared, results }
    }

    pub fn submit(&self, generation: u64, diff: Arc<Diff>, hunks: Vec<HunkRef>) {
        let mut queue = self.shared.lock();
        queue.generation = generation;
        queue.diff = Some(diff);
        queue.pending = hunks.into();
        self.shared.wake.notify_all();
    }

    pub fn prioritize(&self, hunks: &[HunkRef]) {
        let mut queue = self.shared.lock();
        let queue = &mut *queue;
        if queue.diff.is_none() {
            return;
        }
        for hunk in hunks.iter().rev() {
            if let Some(position) = queue.pending.iter().position(|pending| pending == hunk) {
                queue.pending.remove(position);
            }
            queue.pending.push_front(*hunk);
        }
        self.shared.wake.notify_all();
    }

    pub fn cancel(&self) {
        let mut queue = self.shared.lock();
        queue.diff = None;
        queue.pending.clear();
    }

    pub fn is_idle(&self) -> bool {
        let queue = self.shared.lock();
        queue.pending.is_empty() && !queue.busy
    }

    pub fn take_results(&self) -> Vec<DecoratedHunk> {
        self.results.try_iter().collect()
    }
}

impl Drop for DecorationWorker {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.wake.notify_all();
    }
}

fn run(
    shared: &Shared,
    sender: &Sender<DecoratedHunk>,
    decorate: &dyn Fn(&str, &Hunk) -> HunkDecorations,
) {
    loop {
        let (generation, diff, hunk) = {
            let mut queue = shared.lock();
            queue.busy = false;
            loop {
                if queue.closed {
                    return;
                }
                if let (Some(hunk), Some(diff)) = (queue.pending.front().copied(), &queue.diff) {
                    let diff = Arc::clone(diff);
                    queue.pending.pop_front();
                    queue.busy = true;
                    break (queue.generation, diff, hunk);
                }
                queue = shared
                    .wake
                    .wait(queue)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let Some(file) = diff.files.get(hunk.file) else {
            continue;
        };
        let Some(hunk_diff) = file.hunks.get(hunk.hunk) else {
            continue;
        };
        let decorations =
            match panic::catch_unwind(AssertUnwindSafe(|| decorate(file.path(), hunk_diff))) {
                Ok(decorations) => decorations,
                Err(_) => {
                    tracing::error!(path = file.path(), ?hunk, "decorating a hunk panicked");
                    continue;
                }
            };
        let decorated = DecoratedHunk {
            generation,
            hunk,
            decorations,
        };
        if sender.send(decorated).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gitrooter_git::ChangeKind;

    use super::*;
    use crate::diff_view::LineDecoration;
    use crate::diff_view::fixtures::{file, hunk};

    fn diff() -> Arc<Diff> {
        Arc::new(Diff {
            files: vec![file(
                "a.txt",
                ChangeKind::Modified,
                vec![hunk(1, 1, &["+boom"]), hunk(9, 9, &["+fine"])],
            )],
        })
    }

    fn wait_until_idle(worker: &DecorationWorker) {
        let started = Instant::now();
        while !worker.is_idle() {
            assert!(started.elapsed() < Duration::from_secs(10), "worker stuck");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_panicking_hunk_does_not_stop_the_worker() {
        let worker = DecorationWorker::with_decorator(|_, hunk| {
            assert!(hunk.lines[0].text != "boom", "decorator failed");
            HunkDecorations {
                lines: vec![LineDecoration::default(); hunk.lines.len()],
            }
        });
        let first = HunkRef { file: 0, hunk: 0 };
        let second = HunkRef { file: 0, hunk: 1 };
        worker.submit(1, diff(), vec![first, second]);
        wait_until_idle(&worker);
        let hunks: Vec<HunkRef> = worker.take_results().iter().map(|done| done.hunk).collect();
        assert_eq!(hunks, vec![second]);
    }

    #[test]
    fn prioritizing_queues_hunks_that_were_never_submitted() {
        let worker = DecorationWorker::new();
        let second = HunkRef { file: 0, hunk: 1 };
        worker.submit(1, diff(), Vec::new());
        worker.prioritize(&[second]);
        wait_until_idle(&worker);
        let hunks: Vec<HunkRef> = worker.take_results().iter().map(|done| done.hunk).collect();
        assert_eq!(hunks, vec![second]);
        worker.cancel();
        worker.prioritize(&[second]);
        assert!(worker.is_idle());
    }
}
