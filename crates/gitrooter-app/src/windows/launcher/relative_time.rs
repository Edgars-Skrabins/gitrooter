use chrono::{DateTime, Utc};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const WEEK: i64 = 7 * DAY;
const MONTH: i64 = 30 * DAY;
const YEAR: i64 = 365 * DAY;

pub fn relative_time(then: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let seconds = (now - then).num_seconds().max(0);
    if seconds < MINUTE {
        return "just now".to_string();
    }
    if seconds < HOUR {
        return counted(seconds / MINUTE, "minute");
    }
    if seconds < DAY {
        return counted(seconds / HOUR, "hour");
    }
    if seconds < 2 * DAY {
        return "yesterday".to_string();
    }
    if seconds < WEEK {
        return counted(seconds / DAY, "day");
    }
    if seconds < 2 * WEEK {
        return "last week".to_string();
    }
    if seconds < MONTH {
        return counted(seconds / WEEK, "week");
    }
    if seconds < 2 * MONTH {
        return "last month".to_string();
    }
    if seconds < YEAR {
        return counted(seconds / MONTH, "month");
    }
    if seconds < 2 * YEAR {
        return "last year".to_string();
    }
    counted(seconds / YEAR, "year")
}

pub fn opened_label(then: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    then.map(|then| relative_time(then, now))
        .unwrap_or_else(|| "never".to_string())
}

fn counted(count: i64, unit: &str) -> String {
    if count == 1 {
        format!("1 {unit} ago")
    } else {
        format!("{count} {unit}s ago")
    }
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, TimeZone};

    use super::*;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, 15, 12, 0, 0).unwrap()
    }

    fn ago(duration: Duration) -> String {
        relative_time(now() - duration, now())
    }

    #[test]
    fn recent_times_read_as_just_now() {
        assert_eq!(ago(Duration::seconds(0)), "just now");
        assert_eq!(ago(Duration::seconds(59)), "just now");
        assert_eq!(relative_time(now() + Duration::hours(1), now()), "just now");
    }

    #[test]
    fn minutes_and_hours_are_counted() {
        assert_eq!(ago(Duration::minutes(1)), "1 minute ago");
        assert_eq!(ago(Duration::minutes(59)), "59 minutes ago");
        assert_eq!(ago(Duration::hours(1)), "1 hour ago");
        assert_eq!(ago(Duration::hours(23)), "23 hours ago");
    }

    #[test]
    fn days_weeks_months_and_years_are_counted() {
        assert_eq!(ago(Duration::hours(30)), "yesterday");
        assert_eq!(ago(Duration::days(3)), "3 days ago");
        assert_eq!(ago(Duration::days(8)), "last week");
        assert_eq!(ago(Duration::days(21)), "3 weeks ago");
        assert_eq!(ago(Duration::days(40)), "last month");
        assert_eq!(ago(Duration::days(100)), "3 months ago");
        assert_eq!(ago(Duration::days(400)), "last year");
        assert_eq!(ago(Duration::days(365 * 3)), "3 years ago");
    }

    #[test]
    fn never_opened_has_its_own_label() {
        assert_eq!(opened_label(None, now()), "never");
        assert_eq!(
            opened_label(Some(now() - Duration::days(3)), now()),
            "3 days ago"
        );
    }
}
