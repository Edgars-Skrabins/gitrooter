use std::time::Duration;

const SECONDS_PER_MINUTE: u64 = 60;
const FAILURES_BEFORE_NOTICE: u32 = 2;

pub fn fetch_interval(minutes: u32) -> Option<Duration> {
    (minutes > 0).then(|| Duration::from_secs(u64::from(minutes) * SECONDS_PER_MINUTE))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_minutes_disables_fetching() {
        assert_eq!(fetch_interval(0), None);
        assert_eq!(fetch_interval(10), Some(Duration::from_secs(600)));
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
}
