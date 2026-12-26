//! Times on the person's clock. The system's own time zone data and locale are used, so none
//! are in the program.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::sys::clock;

/// A moment on the local calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    /// The year, such as 2026.
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
    /// 1 to 31.
    pub day: u32,
    /// 0 to 23.
    pub hour: u32,
    /// 0 to 59.
    pub minute: u32,
    /// 0 to 60.
    pub second: u32,
    /// Days since Monday, 0 to 6.
    pub weekday: u32,
    /// Seconds east of Greenwich.
    pub offset: i32,
}

/// Seconds since 1970, negative before it.
pub fn seconds(at: SystemTime) -> i64 {
    match at.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_secs()).unwrap_or(i64::MAX),
        Err(before) => -i64::try_from(before.duration().as_secs()).unwrap_or(i64::MAX),
    }
}

/// The moment `seconds` after 1970.
pub fn from_seconds(seconds: i64) -> SystemTime {
    let far = Duration::from_secs(seconds.unsigned_abs());
    let moment = if seconds < 0 {
        UNIX_EPOCH.checked_sub(far)
    } else {
        UNIX_EPOCH.checked_add(far)
    };
    moment.unwrap_or(UNIX_EPOCH)
}

/// Seconds since 1970, now.
pub fn now() -> i64 {
    seconds(SystemTime::now())
}

/// `seconds` on the local calendar.
pub fn local(seconds: i64) -> Local {
    clock::local(seconds)
}

/// The moment a local time names; out of range parts carry over (the 0th is the day before).
pub fn from_local(
    year: i32,
    month: i32,
    day: i32,
    hour: i32,
    minute: i32,
    second: i32,
) -> Option<i64> {
    clock::from_local([year, month, day, hour, minute, second])
}

/// `seconds` written by a `strftime` pattern, in the person's locale.
pub fn format(seconds: i64, pattern: &str) -> String {
    clock::format(seconds, pattern)
}

/// Days since 1970 on the local calendar, to tell today from yesterday.
pub fn local_day(seconds: i64) -> i64 {
    (seconds + i64::from(local(seconds).offset)).div_euclid(86_400)
}

/// A date said against today: "Today 17:10", "Yesterday 09:04", the weekday within the week,
/// "12 Mar" this year, "12 Mar 2025" before.
pub fn relative(seconds: i64, now: i64) -> String {
    let (then, today) = (local(seconds), local(now));
    let clock = format!("{:02}:{:02}", then.hour, then.minute);
    match local_day(now) - local_day(seconds) {
        0 => format!("Today {clock}"),
        1 => format!("Yesterday {clock}"),
        2..=6 => format!("{} {clock}", format(seconds, "%a")),
        _ if then.year == today.year => format!("{} {}", then.day, format(seconds, "%b")),
        _ => format!("{} {} {}", then.day, format(seconds, "%b"), then.year),
    }
}

/// How long ago, in the largest unit that fits: "3 minutes ago", "2 days ago".
pub fn ago(seconds: i64, now: i64) -> String {
    let past = (now - seconds).max(0);
    let (n, unit) = match past {
        0..60 => return "just now".into(),
        60..3_600 => (past / 60, "minute"),
        3_600..86_400 => (past / 3_600, "hour"),
        86_400..2_592_000 => (past / 86_400, "day"),
        2_592_000..31_536_000 => (past / 2_592_000, "month"),
        _ => (past / 31_536_000, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// A date by the chosen pattern, or against today when there is none.
pub fn date(seconds: i64, pattern: &str) -> String {
    if pattern.is_empty() {
        relative(seconds, now())
    } else {
        format(seconds, pattern)
    }
}

/// How long something plays or took: "0:07", "3:25", "1:02:03".
pub fn length(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_times_go_there_and_back() {
        let at = from_local(2026, 3, 12, 9, 4, 5).unwrap();
        let back = local(at);
        assert_eq!(
            (
                back.year,
                back.month,
                back.day,
                back.hour,
                back.minute,
                back.second
            ),
            (2026, 3, 12, 9, 4, 5)
        );
        assert_eq!(back.weekday, 3, "a Thursday");
        assert_eq!(format(at, "%Y-%m-%d %H:%M"), "2026-03-12 09:04");
        assert_eq!(
            from_local(2026, 3, 0, 0, 0, 0),
            from_local(2026, 2, 28, 0, 0, 0)
        );
    }

    #[test]
    fn dates_are_said_against_today() {
        let now = from_local(2026, 12, 20, 12, 0, 0).unwrap();
        let said = |y, mo, d, h| relative(from_local(y, mo, d, h, 4, 0).unwrap(), now);
        assert_eq!(said(2026, 12, 20, 9), "Today 09:04");
        assert_eq!(said(2026, 12, 19, 23), "Yesterday 23:04");
        assert_eq!(said(2026, 12, 16, 9), "Wed 09:04");
        assert_eq!(said(2026, 3, 12, 9), "12 Mar");
        assert_eq!(said(2025, 3, 12, 9), "12 Mar 2025");
    }

    #[test]
    fn strange_times_do_no_harm() {
        assert_eq!(seconds(from_seconds(-5)), -5);
        assert_eq!(format(0, ""), "");
        assert!(format(0, "\0").len() <= 1);
        let _ = local(i64::MAX);
        assert_eq!(ago(10, 0), "just now");
        assert_eq!(ago(0, 7_300), "2 hours ago");
        assert_eq!(length(3_723), "1:02:03");
    }
}
