use std::collections::BTreeSet;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use gitrooter_git::CancelFlag;

const CANCEL_CHECK_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug, Default)]
struct Turns {
    next: u64,
    serving: u64,
    finished: BTreeSet<u64>,
}

#[derive(Debug, Default)]
struct Shared {
    turns: Mutex<Turns>,
    changed: Condvar,
}

impl Shared {
    fn turns(&self) -> MutexGuard<'_, Turns> {
        self.turns.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ActionQueue(Arc<Shared>);

impl ActionQueue {
    pub fn reserve(&self) -> ActionTurn {
        let mut turns = self.0.turns();
        let number = turns.next;
        turns.next += 1;
        ActionTurn {
            shared: Arc::clone(&self.0),
            number,
        }
    }
}

#[derive(Debug)]
pub struct ActionTurn {
    shared: Arc<Shared>,
    number: u64,
}

impl ActionTurn {
    pub fn wait(&self, cancel: &CancelFlag) -> bool {
        let mut turns = self.shared.turns();
        while !cancel.is_cancelled() {
            if turns.serving >= self.number {
                return true;
            }
            turns = self
                .shared
                .changed
                .wait_timeout(turns, CANCEL_CHECK_INTERVAL)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        false
    }
}

impl Drop for ActionTurn {
    fn drop(&mut self) {
        let mut turns = self.shared.turns();
        turns.finished.insert(self.number);
        loop {
            let serving = turns.serving;
            if !turns.finished.remove(&serving) {
                break;
            }
            turns.serving += 1;
        }
        drop(turns);
        self.shared.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[test]
    fn actions_run_one_at_a_time_in_request_order() {
        let queue = ActionQueue::default();
        let (sender, receiver) = mpsc::channel();
        let turns: Vec<ActionTurn> = (0..5).map(|_| queue.reserve()).collect();
        let workers: Vec<_> = turns
            .into_iter()
            .enumerate()
            .rev()
            .map(|(index, turn)| {
                let sender = sender.clone();
                thread::spawn(move || {
                    assert!(turn.wait(&CancelFlag::new()));
                    sender.send((index, "start")).unwrap();
                    thread::sleep(Duration::from_millis(5));
                    sender.send((index, "end")).unwrap();
                })
            })
            .collect();
        for worker in workers {
            worker.join().unwrap();
        }
        let events: Vec<_> = receiver.try_iter().collect();
        let expected: Vec<_> = (0..5)
            .flat_map(|index| [(index, "start"), (index, "end")])
            .collect();
        assert_eq!(events, expected);
    }

    #[test]
    fn abandoned_turns_do_not_block_later_ones() {
        let queue = ActionQueue::default();
        let first = queue.reserve();
        let abandoned = queue.reserve();
        let last = queue.reserve();
        drop(abandoned);
        drop(first);
        assert!(last.wait(&CancelFlag::new()));
        drop(last);
        assert!(queue.reserve().wait(&CancelFlag::new()));
    }

    #[test]
    fn cancelled_actions_leave_the_queue_without_running() {
        let queue = ActionQueue::default();
        let running = queue.reserve();
        let waiting = queue.reserve();
        let last = queue.reserve();
        let cancel = CancelFlag::new();
        let flag = cancel.clone();
        let worker = thread::spawn(move || waiting.wait(&flag));
        thread::sleep(Duration::from_millis(20));
        cancel.cancel();
        assert!(!worker.join().unwrap());
        drop(running);
        assert!(last.wait(&CancelFlag::new()));
    }
}
