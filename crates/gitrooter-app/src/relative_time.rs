use std::time::{SystemTime, UNIX_EPOCH};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const WEEK: i64 = 7 * DAY;
const MONTH: i64 = 30 * DAY;
const YEAR: i64 = 365 * DAY;

struct Age {
    count: i64,
    unit: &'static str,
    short_unit: &'static str,
}

pub fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

pub fn relative_time(now: i64, then: i64) -> String {
    match age(now, then) {
        None => "just now".to_owned(),
        Some(Age {
            count: 1,
            unit: "day",
            ..
        }) => "yesterday".to_owned(),
        Some(Age { count: 1, unit, .. }) => format!("1 {unit} ago"),
        Some(Age { count, unit, .. }) => format!("{count} {unit}s ago"),
    }
}

pub fn relative_time_short(now: i64, then: i64) -> String {
    age(now, then).map_or_else(
        || "now".to_owned(),
        |age| format!("{}{}", age.count, age.short_unit),
    )
}

fn age(now: i64, then: i64) -> Option<Age> {
    let elapsed = now.saturating_sub(then);
    let (length, unit, short_unit) = match elapsed {
        elapsed if elapsed < MINUTE => return None,
        elapsed if elapsed < HOUR => (MINUTE, "minute", "m"),
        elapsed if elapsed < DAY => (HOUR, "hour", "h"),
        elapsed if elapsed < 2 * WEEK => (DAY, "day", "d"),
        elapsed if elapsed < 2 * MONTH => (WEEK, "week", "w"),
        elapsed if elapsed < YEAR => (MONTH, "month", "mo"),
        _ => (YEAR, "year", "y"),
    };
    Some(Age {
        count: elapsed / length,
        unit,
        short_unit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_750_000_000;

    #[test]
    fn both_forms_change_at_the_same_ages() {
        let cases = [
            (-300, "just now", "now"),
            (0, "just now", "now"),
            (59, "just now", "now"),
            (MINUTE, "1 minute ago", "1m"),
            (59 * MINUTE, "59 minutes ago", "59m"),
            (HOUR, "1 hour ago", "1h"),
            (23 * HOUR, "23 hours ago", "23h"),
            (DAY + HOUR, "yesterday", "1d"),
            (2 * DAY, "2 days ago", "2d"),
            (13 * DAY, "13 days ago", "13d"),
            (2 * WEEK, "2 weeks ago", "2w"),
            (59 * DAY, "8 weeks ago", "8w"),
            (2 * MONTH, "2 months ago", "2mo"),
            (364 * DAY, "12 months ago", "12mo"),
            (YEAR, "1 year ago", "1y"),
            (10 * YEAR, "10 years ago", "10y"),
        ];
        for (elapsed, long, short) in cases {
            assert_eq!(relative_time(NOW, NOW - elapsed), long, "{elapsed}");
            assert_eq!(relative_time_short(NOW, NOW - elapsed), short, "{elapsed}");
        }
    }

    #[test]
    fn the_clock_is_after_2020() {
        assert!(now_seconds() > 1_577_836_800);
    }
}
