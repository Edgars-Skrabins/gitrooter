use std::time::{SystemTime, UNIX_EPOCH};

const JUST_NOW: i64 = 10;
const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const MONTH: i64 = 30 * DAY;
const YEAR: i64 = 365 * DAY;

pub fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

pub fn relative_time(now: i64, then: i64) -> String {
    let elapsed = now.saturating_sub(then).max(0);
    match elapsed {
        seconds if seconds < JUST_NOW => "now".to_owned(),
        seconds if seconds < MINUTE => format!("{seconds}s"),
        seconds if seconds < HOUR => format!("{}m", seconds / MINUTE),
        seconds if seconds < DAY => format!("{}h", seconds / HOUR),
        seconds if seconds < MONTH => format!("{}d", seconds / DAY),
        seconds if seconds < YEAR => format!("{}mo", seconds / MONTH),
        seconds => format!("{}y", seconds / YEAR),
    }
}

pub fn relative_time_label(now: i64, then: i64) -> String {
    let elapsed = now.saturating_sub(then).max(0);
    let (amount, unit) = match elapsed {
        seconds if seconds < JUST_NOW => return "Changed just now".to_owned(),
        seconds if seconds < MINUTE => (seconds, "second"),
        seconds if seconds < HOUR => (seconds / MINUTE, "minute"),
        seconds if seconds < DAY => (seconds / HOUR, "hour"),
        seconds if seconds < MONTH => (seconds / DAY, "day"),
        seconds if seconds < YEAR => (seconds / MONTH, "month"),
        seconds => (seconds / YEAR, "year"),
    };
    let plural = if amount == 1 { "" } else { "s" };
    format!("Changed {amount} {unit}{plural} ago")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_times_use_the_largest_whole_unit() {
        let now = 1_000_000_000;
        let cases = [
            (0, "now"),
            (9, "now"),
            (12, "12s"),
            (59, "59s"),
            (60, "1m"),
            (4 * MINUTE + 59, "4m"),
            (HOUR, "1h"),
            (23 * HOUR, "23h"),
            (DAY, "1d"),
            (29 * DAY, "29d"),
            (MONTH, "1mo"),
            (YEAR - 1, "12mo"),
            (2 * YEAR, "2y"),
        ];
        for (elapsed, expected) in cases {
            assert_eq!(relative_time(now, now - elapsed), expected, "{elapsed}");
        }
    }

    #[test]
    fn future_times_count_as_now() {
        assert_eq!(relative_time(100, 500), "now");
        assert_eq!(relative_time_label(100, 500), "Changed just now");
    }

    #[test]
    fn labels_spell_out_the_unit() {
        assert_eq!(
            relative_time_label(100, 99 - MINUTE),
            "Changed 1 minute ago"
        );
        assert_eq!(
            relative_time_label(100, 100 - 3 * HOUR),
            "Changed 3 hours ago"
        );
        assert_eq!(relative_time_label(100, 100 - 45), "Changed 45 seconds ago");
    }

    #[test]
    fn the_clock_is_after_2020() {
        assert!(now_seconds() > 1_577_836_800);
    }
}
