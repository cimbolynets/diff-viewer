//! When something happened, in a few words.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// "3 h ago".
pub fn ago(t: SystemTime) -> String {
    let s = t.elapsed().map(|d| d.as_secs()).unwrap_or(0);
    match s {
        0..60 => "just now".to_owned(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86400 => format!("{} h ago", s / 3600),
        86400..172_800 => "1 day ago".to_owned(),
        _ => format!("{} days ago", s / 86400),
    }
}

/// "3 h" since a unix time, where there is little room; its date once it is a month old.
pub fn short(unix: i64) -> String {
    shortened(when(unix))
}

/// "3 h", and "45 d" once it is a month old: never longer than a few characters.
pub fn age(t: SystemTime) -> String {
    shortened(ago(t))
}

fn shortened(s: String) -> String {
    match s.strip_suffix(" ago") {
        Some(age) => age.replace(" days", " d").replace(" day", " d"),
        None if s == "just now" => "now".to_owned(),
        None => s,
    }
}

/// "3 h ago" for a unix time, or its date ("2023-11-16") once it is a month old.
pub fn when(unix: i64) -> String {
    let t = UNIX_EPOCH + Duration::from_secs(unix.max(0) as u64);
    match t.elapsed() {
        Ok(d) if d.as_secs() >= 30 * 86_400 => {
            let (y, m, day) = civil(unix.div_euclid(86_400));
            format!("{y}-{m:02}-{day:02}")
        }
        _ => ago(t),
    }
}

/// (year, month, day) of a day count since 1970-01-01 (UTC; H. Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_read_naturally() {
        let ago = |s: u64| ago(SystemTime::now() - Duration::from_secs(s));
        assert_eq!([30, 90, 7200, 100_000, 200_000].map(ago), ["just now", "1 min ago", "2 h ago", "1 day ago", "2 days ago"]);
    }

    #[test]
    fn short_ages() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
        assert_eq!([30, 90, 7200, 100_000, 200_000].map(|s| short(now - s)), ["now", "1 min", "2 h", "1 d", "2 d"]);
        assert_eq!(short(1_700_092_800), "2023-11-16");
        assert_eq!([30, 7200, 400 * 86_400].map(|s| age(SystemTime::now() - Duration::from_secs(s))), ["now", "2 h", "400 d"]);
    }

    #[test]
    fn dates_from_day_counts() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19_677), (2023, 11, 16));
        assert_eq!(civil(11_016), (2000, 2, 29));
        assert_eq!(civil(-1), (1969, 12, 31));
    }
}
