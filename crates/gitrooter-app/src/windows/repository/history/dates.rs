use std::time::{SystemTime, UNIX_EPOCH};

use gitrooter_git::Timestamp;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const WEEK: i64 = 7 * DAY;
const MONTH: i64 = 30 * DAY;
const YEAR: i64 = 365 * DAY;

pub fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

pub fn relative_date(now: i64, then: i64) -> String {
    let elapsed = now.saturating_sub(then);
    if elapsed < MINUTE {
        "just now".to_owned()
    } else if elapsed < HOUR {
        ago(elapsed / MINUTE, "minute")
    } else if elapsed < DAY {
        ago(elapsed / HOUR, "hour")
    } else if elapsed < 2 * DAY {
        "yesterday".to_owned()
    } else if elapsed < 2 * WEEK {
        ago(elapsed / DAY, "day")
    } else if elapsed < 2 * MONTH {
        ago(elapsed / WEEK, "week")
    } else if elapsed < YEAR {
        ago(elapsed / MONTH, "month")
    } else {
        ago(elapsed / YEAR, "year")
    }
}

pub fn absolute_date(time: Timestamp) -> String {
    let offset = i64::from(time.offset_seconds);
    let local = time.seconds.saturating_add(offset);
    let (year, month, day) = civil_date(local.div_euclid(DAY));
    let seconds = local.rem_euclid(DAY);
    let sign = if offset < 0 { '-' } else { '+' };
    let offset_minutes = offset.abs() / MINUTE;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} {sign}{:02}{:02}",
        seconds / HOUR,
        seconds % HOUR / MINUTE,
        offset_minutes / 60,
        offset_minutes % 60
    )
}

fn ago(count: i64, unit: &str) -> String {
    if count == 1 {
        format!("1 {unit} ago")
    } else {
        format!("{count} {unit}s ago")
    }
}

fn civil_date(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_750_000_000;

    #[test]
    fn recent_times_read_as_minutes_and_hours() {
        assert_eq!(relative_date(NOW, NOW), "just now");
        assert_eq!(relative_date(NOW, NOW + 300), "just now");
        assert_eq!(relative_date(NOW, NOW - 59), "just now");
        assert_eq!(relative_date(NOW, NOW - 60), "1 minute ago");
        assert_eq!(relative_date(NOW, NOW - 59 * MINUTE), "59 minutes ago");
        assert_eq!(relative_date(NOW, NOW - HOUR), "1 hour ago");
        assert_eq!(relative_date(NOW, NOW - 23 * HOUR), "23 hours ago");
    }

    #[test]
    fn older_times_read_as_days_weeks_months_and_years() {
        assert_eq!(relative_date(NOW, NOW - DAY - HOUR), "yesterday");
        assert_eq!(relative_date(NOW, NOW - 2 * DAY), "2 days ago");
        assert_eq!(relative_date(NOW, NOW - 13 * DAY), "13 days ago");
        assert_eq!(relative_date(NOW, NOW - 2 * WEEK), "2 weeks ago");
        assert_eq!(relative_date(NOW, NOW - 59 * DAY), "8 weeks ago");
        assert_eq!(relative_date(NOW, NOW - 2 * MONTH), "2 months ago");
        assert_eq!(relative_date(NOW, NOW - 364 * DAY), "12 months ago");
        assert_eq!(relative_date(NOW, NOW - YEAR), "1 year ago");
        assert_eq!(relative_date(NOW, NOW - 10 * YEAR), "10 years ago");
    }

    #[test]
    fn absolute_dates_use_the_commit_offset() {
        let utc = Timestamp {
            seconds: 1_700_000_000,
            offset_seconds: 0,
        };
        assert_eq!(absolute_date(utc), "2023-11-14 22:13 +0000");
        let ahead = Timestamp {
            seconds: 1_700_000_000,
            offset_seconds: 5 * 3_600 + 30 * 60,
        };
        assert_eq!(absolute_date(ahead), "2023-11-15 03:43 +0530");
        let behind = Timestamp {
            seconds: 0,
            offset_seconds: -7 * 3_600,
        };
        assert_eq!(absolute_date(behind), "1969-12-31 17:00 -0700");
    }

    #[test]
    fn civil_dates_handle_leap_years() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(11_016), (2000, 2, 29));
        assert_eq!(civil_date(19_782), (2024, 2, 29));
        assert_eq!(civil_date(-1), (1969, 12, 31));
    }
}
