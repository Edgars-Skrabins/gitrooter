use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::Duration;

const SECONDS_PER_MINUTE: u64 = 60;
const FAILURES_BEFORE_NOTICE: u32 = 2;

pub fn fetch_interval(minutes: u32) -> Option<Duration> {
    (minutes > 0).then(|| Duration::from_secs(u64::from(minutes) * SECONDS_PER_MINUTE))
}

pub fn rescheduled(current: Option<Duration>, minutes: u32) -> Option<Option<Duration>> {
    let wanted = fetch_interval(minutes);
    (wanted != current).then_some(wanted)
}

#[derive(Debug, Default)]
pub struct FetchFailures {
    consecutive: u32,
}

impl FetchFailures {
    pub fn record(&mut self, succeeded: bool) -> bool {
        if succeeded {
            self.consecutive = 0;
            return false;
        }
        self.consecutive = self.consecutive.saturating_add(1);
        self.consecutive == FAILURES_BEFORE_NOTICE
    }
}

#[derive(Debug, Clone, Default)]
pub struct NetworkLock(Arc<Mutex<()>>);

impl NetworkLock {
    pub fn acquire(&self) -> MutexGuard<'_, ()> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn try_acquire(&self) -> Option<MutexGuard<'_, ()>> {
        match self.0.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;

    use super::*;

    #[test]
    fn zero_minutes_disables_fetching() {
        assert_eq!(fetch_interval(0), None);
        assert_eq!(fetch_interval(10), Some(Duration::from_secs(600)));
    }

    #[test]
    fn interval_changes_reschedule_and_reenable_fetching() {
        let ten = Some(Duration::from_secs(600));
        assert_eq!(rescheduled(ten, 10), None);
        assert_eq!(rescheduled(ten, 0), Some(None));
        assert_eq!(rescheduled(None, 0), None);
        assert_eq!(rescheduled(None, 10), Some(ten));
        assert_eq!(rescheduled(ten, 1), Some(Some(Duration::from_secs(60))));
    }

    #[test]
    fn one_failure_stays_silent() {
        let mut failures = FetchFailures::default();
        assert!(!failures.record(false));
        assert!(!failures.record(true));
        assert!(!failures.record(false));
    }

    #[test]
    fn the_second_failure_in_a_row_is_reported_once() {
        let mut failures = FetchFailures::default();
        assert!(!failures.record(false));
        assert!(failures.record(false));
        assert!(!failures.record(false));
        assert!(!failures.record(false));
        assert!(!failures.record(true));
        assert!(!failures.record(false));
        assert!(failures.record(false));
    }

    #[test]
    fn automatic_fetches_skip_while_a_network_action_runs() {
        let lock = NetworkLock::default();
        let held = lock.acquire();
        assert!(lock.try_acquire().is_none());
        drop(held);
        assert!(lock.try_acquire().is_some());
    }

    #[test]
    fn network_actions_wait_for_each_other() {
        let lock = NetworkLock::default();
        let held = lock.acquire();
        let (sender, receiver) = mpsc::channel();
        let waiting = lock.clone();
        let worker = thread::spawn(move || {
            let _guard = waiting.acquire();
            sender.send(()).unwrap();
        });
        assert!(receiver.recv_timeout(Duration::from_millis(100)).is_err());
        drop(held);
        assert!(receiver.recv_timeout(Duration::from_secs(5)).is_ok());
        worker.join().unwrap();
    }
}
