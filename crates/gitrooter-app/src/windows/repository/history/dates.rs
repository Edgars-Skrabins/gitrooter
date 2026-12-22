use gitrooter_git::Timestamp;
use jiff::tz::Offset;

const FORMAT: &str = "%Y-%m-%d %H:%M %z";

pub fn absolute_date(time: Timestamp) -> String {
    let moment = jiff::Timestamp::from_second(time.seconds).unwrap_or_default();
    let offset = Offset::from_seconds(time.offset_seconds).unwrap_or(Offset::UTC);
    moment
        .to_zoned_datetime(offset.to_time_zone())
        .strftime(FORMAT)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn impossible_dates_do_not_fail() {
        let far = Timestamp {
            seconds: i64::MAX,
            offset_seconds: i32::MAX,
        };
        assert_eq!(absolute_date(far), "1970-01-01 00:00 +0000");
    }
}
