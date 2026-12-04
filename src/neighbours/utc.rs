//! A transcript's timestamp as seconds since 1970: how long ago a
//! neighbour edited a file, without a date library for one subtraction.

/// `2026-12-04T14:16:05.120Z` (UTC) as seconds since 1970-01-01.
pub fn seconds(timestamp: &str) -> Option<u64> {
    let number = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = timestamp.get(range)?;
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let separators = [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')];
    if separators
        .iter()
        .any(|&(at, mark)| timestamp.as_bytes().get(at) != Some(&mark))
    {
        return None;
    }
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let total = days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second;
    u64::try_from(total).ok()
}

/// Days from 1970-01-01 to the date (proleptic Gregorian), after Howard
/// Hinnant's `days_from_civil`.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timestamp_is_the_seconds_since_1970() {
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2026-12-04T14:16:05.120Z"), Some(1_796_393_765));
        assert_eq!(seconds("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(seconds("2024-02-29T23:59:59Z"), Some(1_709_251_199));
        for broken in [
            "",
            "2026-12-04",
            "2026-12-04 14:16:05",
            "2026-13-04T14:16:05Z",
            "2026-12-00T14:16:05Z",
            "2026-12-04T24:00:00Z",
            "2026-12-04T14:60:00Z",
            "20x6-12-04T14:16:05Z",
            "1969-12-31T23:59:59Z",
            "2026-12-04T14:16:+5Z",
        ] {
            assert_eq!(seconds(broken), None, "{broken}");
        }
    }
}
