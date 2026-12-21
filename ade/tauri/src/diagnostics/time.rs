//! Calendar arithmetic for the few places that print or read a time: no clock library is among the dependencies.

/// Days since 1970-01-01 of a civil date in the proleptic Gregorian calendar.
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month = i64::from(month);
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The civil date of a day count since 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = (if month_index < 10 { month_index + 3 } else { month_index - 9 }) as u32;
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// Milliseconds since the Unix epoch of a UTC date and time.
pub fn epoch_ms(year: i64, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> u64 {
    let seconds = days_from_civil(year, month, day) * 86_400 + i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second);
    u64::try_from(seconds).unwrap_or(0) * 1000
}

fn parts(ms: u64) -> (i64, u32, u32, u64, u64, u64) {
    let seconds = ms / 1000;
    let (year, month, day) = civil_from_days((seconds / 86_400) as i64);
    let rest = seconds % 86_400;
    (year, month, day, rest / 3600, rest % 3600 / 60, rest % 60)
}

/// `2026-12-20T17:05:11Z` for milliseconds since the Unix epoch.
pub fn iso(ms: u64) -> String {
    let (year, month, day, hour, minute, second) = parts(ms);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// The same time as a file name: `2026-12-20T17-05-11Z`, with no character a file system refuses.
pub fn file_stamp(ms: u64) -> String {
    iso(ms).replace(':', "-")
}

pub fn now_ms() -> u64 {
    ade_core::store::now_ms()
}

/// A duration as a person types it: `45s`, `30m`, `2h`, `1d`.
pub fn parse_duration(text: &str) -> Option<std::time::Duration> {
    let text = text.trim();
    let unit = text.chars().last()?;
    let count: u64 = text[..text.len() - unit.len_utf8()].parse().ok()?;
    let seconds = match unit {
        's' => count,
        'm' => count.checked_mul(60)?,
        'h' => count.checked_mul(3600)?,
        'd' => count.checked_mul(86_400)?,
        _ => return None,
    };
    (seconds > 0).then(|| std::time::Duration::from_secs(seconds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_survives_the_round_trip_and_prints_as_iso() {
        for (year, month, day) in [(1970, 1, 1), (2000, 2, 29), (2026, 12, 20), (2027, 1, 1), (2100, 3, 1)] {
            assert_eq!(civil_from_days(days_from_civil(year, month, day)), (year, month, day));
        }
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        // 2026-12-20 17:05:11 UTC.
        let ms = epoch_ms(2026, 12, 20, 17, 5, 11);
        assert_eq!(ms, 1_797_786_311_000);
        assert_eq!(iso(ms + 999), "2026-12-20T17:05:11Z");
        assert_eq!(file_stamp(ms), "2026-12-20T17-05-11Z");
    }

    #[test]
    fn a_duration_needs_a_count_and_a_unit() {
        assert_eq!(parse_duration("30m"), Some(std::time::Duration::from_secs(1800)));
        assert_eq!(parse_duration(" 2h "), Some(std::time::Duration::from_secs(7200)));
        assert_eq!(parse_duration("45s"), Some(std::time::Duration::from_secs(45)));
        assert_eq!(parse_duration("1d"), Some(std::time::Duration::from_secs(86_400)));
        for bad in ["", "m", "30", "0m", "-5m", "1.5h", "30 minutes", "5ż"] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
    }
}
