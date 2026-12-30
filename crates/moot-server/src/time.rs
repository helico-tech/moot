//! A moment, as somebody types it and as people read it on a command line: contract.md, section 1, `Time` and `When`. In UTC, so no
//! library for dates is needed.

use moot_api::{ApiError, Time, When};

use crate::input::invalid;

/// In milliseconds.
pub(crate) const DAY: i64 = 86_400_000;

/// The days from 1970-01-01 to a date, and back: Howard Hinnant's civil calendar.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, doy) = (y.div_euclid(400), (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1);
    let yoe = y.rem_euclid(400);
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

pub(crate) fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

/// `2026-03-12` (midnight UTC), `3d` or `12h` (ago), or Unix milliseconds.
fn parse(typed: &str, now: i64) -> Option<i64> {
    let ago = |end, unit: i64| typed.strip_suffix(end)?.parse::<u32>().ok().map(|n| now - i64::from(n) * unit);
    let date = || {
        if typed.len() != 10 {
            return None;
        }
        let mut parts = typed.splitn(3, '-').map(|part| part.parse::<u32>().ok().map(i64::from));
        let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
        let day = days(y, m, d);
        // Back again, because there is no 30 February.
        (civil(day) == (y, m, d)).then_some(day * DAY)
    };
    ago('d', DAY).or_else(|| ago('h', 3_600_000)).or_else(|| typed.parse().ok()).or_else(date)
}

/// The moment that somebody asks for.
pub fn moment(when: &When, now: i64) -> Result<Time, ApiError> {
    match when {
        When::At(at) => Ok(*at),
        When::Text(typed) => {
            let at = parse(typed.trim(), now).map(Time);
            at.ok_or_else(|| invalid("Write a date (2026-03-12), or how long ago (3d, 12h)."))
        }
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// `3 December`, and with the year when it is another one than now. In UTC: nobody knows where the reader is.
pub fn day(at: Time, now: Time) -> String {
    let (year, m, d) = civil(at.0.div_euclid(DAY));
    let month = usize::try_from(m - 1).ok().and_then(|m| MONTHS.get(m)).copied().unwrap_or_default();
    if year == civil(now.0.div_euclid(DAY)).0 { format!("{d} {month}") } else { format!("{d} {month} {year}") }
}

/// `2 hours ago`. Nobody knows it better than to the hour: that is how it is noted.
pub fn ago(at: Time, now: Time) -> String {
    let hours = (now.0 - at.0) / 3_600_000;
    let (count, unit) = if hours < 48 { (hours, "hour") } else { (hours / 24, "day") };
    match count {
        ..=0 => "in the last hour".into(),
        1 => format!("1 {unit} ago"),
        _ => format!("{count} {unit}s ago"),
    }
}

/// `2026-03-12 14:30Z`
pub fn show(ms: i64) -> String {
    let ((y, m, d), min) = (civil(ms.div_euclid(DAY)), ms.rem_euclid(DAY) / 60_000);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}Z", min / 60, min % 60)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn a_moment_as_one_types_it() {
        let now = 1_773_325_800_000; // 2026-03-12 14:30Z
        for (typed, moment) in [
            ("2026-03-12", 1_773_273_600_000),
            ("2024-02-29", 1_709_164_800_000),
            ("1970-01-01", 0),
            ("3d", now - 3 * 86_400_000),
            ("12h", now - 12 * 3_600_000),
            ("0d", now),
            ("1773325800000", now),
        ] {
            assert_eq!(parse(typed, now), Some(moment), "{typed}");
        }
        for typed in [
            "",
            "d",
            "yesterday",
            "2026-02-30",
            "2026-3-12",
            "2026-13-01",
            "12-03-2026",
            "3 d",
            "-3d",
            "99999999999d",
            "4294967295-01-01",
        ] {
            assert!(parse(typed, now).is_none(), "{typed}");
        }
    }

    #[test]
    fn show() {
        for (ms, text) in [
            (1_773_325_800_000, "2026-03-12 14:30Z"),
            (0, "1970-01-01 00:00Z"),
            (951_782_399_999, "2000-02-28 23:59Z"),
            (951_782_400_000, "2000-02-29 00:00Z"),
            (-1, "1969-12-31 23:59Z"),
        ] {
            assert_eq!(super::show(ms), text);
        }
    }
}
