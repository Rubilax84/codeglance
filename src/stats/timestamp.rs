//! The time of a transcript line, from its RFC 3339 `timestamp`, in seconds
//! since the epoch; the crate has no time library to read it.

/// Seconds since 1970 of an RFC 3339 time (`2026-12-10T08:30:00.123Z`, or
/// with a `+hh:mm` offset); the fraction is dropped.
pub(super) fn epoch_seconds(text: &str) -> Option<i64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if text.get(4..5)? != "-" || text.get(10..11)? != "T" || !(1..=12).contains(&month) {
        return None;
    }
    let rest = text.get(19..)?;
    let rest = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match rest.as_bytes().first()? {
        b'Z' => 0,
        sign @ (b'+' | b'-') => {
            let hours = rest.get(1..3)?.parse::<i64>().ok()?;
            let minutes = rest.get(4..6)?.parse::<i64>().ok()?;
            let seconds = hours * 3_600 + minutes * 60;
            if *sign == b'+' { seconds } else { -seconds }
        }
        _ => return None,
    };
    // Days from civil (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let year_of_era = y - era * 400;
    let shifted_month = (month + 9) % 12;
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second - offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_read_with_its_offset_and_a_malformed_one_is_none() {
        let utc = epoch_seconds("2026-12-10T08:30:00Z").unwrap();
        assert_eq!(epoch_seconds("2026-12-10T08:30:00.789Z"), Some(utc));
        assert_eq!(epoch_seconds("2026-12-10T10:30:00+02:00"), Some(utc));
        assert_eq!(epoch_seconds("2026-12-10T06:00:00-02:30"), Some(utc));
        assert_eq!(epoch_seconds("1970-01-02T00:00:00Z"), Some(86_400));
        assert_eq!(epoch_seconds("2026-12-10"), None);
        assert_eq!(epoch_seconds("2026-12-10T08:30:00"), None);
        assert_eq!(epoch_seconds("2026-13-10T08:30:00Z"), None);
        assert_eq!(epoch_seconds("not a time at all!!"), None);
    }
}
