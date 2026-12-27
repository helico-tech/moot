//! Times as people read them.

const DAY: i64 = 86_400_000;

/// The date of a day since 1970-01-01 (Howard Hinnant's civil calendar).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

/// `2026-03-12 14:30Z`
pub fn show(ms: i64) -> String {
    let ((y, m, d), min) = (civil(ms.div_euclid(DAY)), ms.rem_euclid(DAY) / 60_000);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}Z", min / 60, min % 60)
}

#[cfg(test)]
mod tests {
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
