//! When a claim ends, as a person reads it: `2026-12-09 14:05 UTC (40 min
//! left)`. UTC, since nothing here knows the reader's time zone.

const MICROS_PER_MINUTE: u64 = 60_000_000;
const MINUTES_PER_DAY: u64 = 24 * 60;

/// `until` in the board's microseconds since 1970, and how long after
/// `now` that is, to the minute rounded up.
pub fn until(until: u64, now: u64) -> String {
    let minutes = until / MICROS_PER_MINUTE;
    let (year, month, day) = civil(minutes / MINUTES_PER_DAY);
    let of_day = minutes % MINUTES_PER_DAY;
    let left = until.saturating_sub(now).div_ceil(MICROS_PER_MINUTE);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC ({left} min left)",
        of_day / 60,
        of_day % 60
    )
}

/// The date `days` after 1970-01-01, in the proleptic Gregorian calendar
/// (Howard Hinnant's `civil_from_days`, for days on or after the epoch).
fn civil(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_fall_on_the_calendar() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(59), (1970, 3, 1), "past February");
        assert_eq!(civil(11_016), (2000, 2, 29), "a leap day of a 400th year");
        assert_eq!(civil(20_796), (2026, 12, 9));
    }

    #[test]
    fn the_end_is_the_time_of_day_and_the_minutes_left() {
        let at = 20_796 * MINUTES_PER_DAY * MICROS_PER_MINUTE;
        let end = at + (14 * 60 + 5) * MICROS_PER_MINUTE;
        assert_eq!(
            until(end, end - 40 * MICROS_PER_MINUTE + 1),
            "2026-12-09 14:05 UTC (40 min left)"
        );
        assert_eq!(until(at, at), "2026-12-09 00:00 UTC (0 min left)");
    }
}
