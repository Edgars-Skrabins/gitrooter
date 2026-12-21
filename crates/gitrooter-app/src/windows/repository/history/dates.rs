use gitrooter_git::Timestamp;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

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
