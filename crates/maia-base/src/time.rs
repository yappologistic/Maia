//! Times on the person's clock. The system's own time zone data and locale are used, so none
//! are in the program.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::sys::{clock, dates};

mod way;

pub use way::{Form, Names, Near, Way};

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

/// The number of a day of the calendar, counted from the first of January 1970. A month or a day
/// that is out of range counts on from the start of the year or the month.
///
/// The year is counted from March, which puts the leap day at its end: then the months before it
/// are of the same lengths every year. (After Howard Hinnant's days algorithms.)
pub fn day_of(year: i64, month: i64, day: i64) -> i64 {
    let since_march = month - 3;
    let year = year + since_march.div_euclid(12);
    let month = since_march.rem_euclid(12);
    let (era, of_era) = (year.div_euclid(400), year.rem_euclid(400));
    let of_year = (153 * month + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// Year, month from 1 to 12 and day from 1 to 31 of the day with this number.
pub fn from_day(day: i64) -> (i64, u32, u32) {
    let day = day.saturating_add(719_468);
    let (era, of_era) = (day.div_euclid(146_097), day.rem_euclid(146_097));
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    (year, month as u32, day as u32)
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

/// How much room there is for a date, from all that is said of it to the day alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// "Today at 11:22 PM", "Dec 24, 2026 at 9:04 AM".
    Wide,
    /// "Today, 11:22 PM", "12/24/26, 9:04 AM".
    Narrow,
    /// "Today", "12/24/26".
    Day,
}

/// How a system writes dates, as `strftime` patterns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Patterns<'a> {
    /// A day with the name of its month.
    pub day: &'a str,
    /// A day in figures.
    pub short: &'a str,
    /// The time of day.
    pub clock: &'a str,
}

impl Patterns<'static> {
    /// As macOS has them for English in the United States.
    pub const AMERICAN: Self = Self {
        day: "%b %-d, %Y",
        short: "%-m/%-d/%y",
        clock: "%-I:%M\u{202f}%p",
    };
}

/// A date said against today as the file manager of macOS says it, in `room`.
pub fn as_macos(seconds: i64, now: i64, patterns: Patterns<'_>, room: Room) -> String {
    let clock = || format(seconds, patterns.clock);
    let day = match local_day(now) - local_day(seconds) {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        _ if room == Room::Wide => format(seconds, patterns.day),
        _ => format(seconds, patterns.short),
    };
    match room {
        Room::Wide => format!("{day} at {}", clock()),
        Room::Narrow => format!("{day}, {}", clock()),
        Room::Day => day,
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

/// How the system writes dates, while that is followed and was read.
static WAY: RwLock<Option<Arc<Way>>> = RwLock::new(None);
/// How often that became another one.
static TURNS: AtomicU64 = AtomicU64::new(0);
/// Whether it is followed.
static FOLLOWED: Mutex<bool> = Mutex::new(false);

/// Whether [`way`] is wanted, from the next [`read_way`] on. Without that it is `None` at once.
pub fn follow_way(on: bool) {
    let mut followed = FOLLOWED.lock().unwrap_or_else(PoisonError::into_inner);
    *followed = on;
    if !on {
        take_way(None);
    }
}

/// Reads anew how the system writes dates, where that is followed. True when it is another way now.
/// Blocks. Where the system has none, or one that Maia cannot write, it is `None`.
pub fn read_way() -> bool {
    let followed = FOLLOWED.lock().unwrap_or_else(PoisonError::into_inner);
    *followed && take_way(dates::way())
}

fn take_way(new: Option<Way>) -> bool {
    let mut way = WAY.write().unwrap_or_else(PoisonError::into_inner);
    if way.as_deref() == new.as_ref() {
        return false;
    }
    *way = new.map(Arc::new);
    TURNS.fetch_add(1, Ordering::Release);
    true
}

/// Another number whenever dates are written another way than before.
pub fn way_turns() -> u64 {
    TURNS.load(Ordering::Acquire)
}

/// How the system writes dates, where that is followed and known. It costs no call to the system, so
/// every row of a list can ask.
pub fn way() -> Option<Arc<Way>> {
    WAY.read().unwrap_or_else(PoisonError::into_inner).clone()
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
    fn days_have_a_number_and_go_there_and_back() {
        assert_eq!((day_of(1970, 1, 1), day_of(2026, 10, 12)), (0, 20_738));
        assert_eq!(day_of(2024, 2, 30), day_of(2024, 3, 1));
        assert_eq!(day_of(2025, 14, 1), day_of(2026, 2, 1));
        assert_eq!(day_of(2025, 0, 31), day_of(2024, 12, 31));
        for day in (-900_000..900_000).step_by(37) {
            let (year, month, of_month) = from_day(day);
            assert_eq!(day_of(year, month.into(), of_month.into()), day);
            assert!((1..=12).contains(&month) && (1..=31).contains(&of_month));
        }
        assert_eq!(from_day(day_of(1900, 2, 28) + 1), (1900, 3, 1));
        assert_eq!(from_day(day_of(2000, 2, 28) + 1), (2000, 2, 29));
    }

    #[test]
    fn dates_of_macos_get_shorter_with_the_room_for_them() {
        let now = from_local(2026, 12, 31, 23, 30, 0).unwrap();
        let said = |day, hour, room| {
            let at = from_local(2026, 12, day, hour, 4, 0).unwrap();
            as_macos(at, now, Patterns::AMERICAN, room)
        };
        assert_eq!(said(31, 0, Room::Wide), "Today at 12:04\u{202f}AM");
        assert_eq!(said(30, 23, Room::Narrow), "Yesterday, 11:04\u{202f}PM");
        assert_eq!(said(29, 9, Room::Wide), "Dec 29, 2026 at 9:04\u{202f}AM");
        assert_eq!(said(9, 9, Room::Narrow), "12/9/26, 9:04\u{202f}AM");
        assert_eq!(said(9, 9, Room::Day), "12/9/26");
    }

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
