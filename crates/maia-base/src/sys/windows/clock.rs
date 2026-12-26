//! The person's time zone, and dates as the person's region writes them.

use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{
    DATE_SHORTDATE, GetDateFormatEx, GetLocaleInfoEx, GetTimeFormatEx, LOCALE_S1159, LOCALE_S2359,
    LOCALE_SABBREVDAYNAME1, LOCALE_SABBREVMONTHNAME1, LOCALE_SDAYNAME1, LOCALE_SMONTHNAME1,
    TIME_FORMAT_FLAGS,
};
use windows::Win32::System::Time::{
    GetTimeZoneInformationForYear, SystemTimeToTzSpecificLocalTime, TIME_ZONE_INFORMATION,
};
use windows::core::PCWSTR;

use crate::time::Local;

/// Days from 1970 to a date of the calendar, after Howard Hinnant's `days_from_civil`. The day
/// may be any number, and counts on from the start of the month.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let (year, month) = (
        year + (month - 1).div_euclid(12),
        (month - 1).rem_euclid(12),
    );
    // Years that begin in March have the odd day at their end.
    let (year, month) = if month < 2 {
        (year - 1, month + 10)
    } else {
        (year, month - 2)
    };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * month + 2) / 5;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year + day - 1 - 719_468
}

/// The date that is `days` after 1970, after `civil_from_days` of the same.
fn date(days: i64) -> (i64, u16, u16) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let (month, later) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    (year + era * 400 + later, month as u16, day as u16)
}

/// A moment in the parts of the system, which knows the years 1601 to 30827.
fn parts(seconds: i64) -> Option<SYSTEMTIME> {
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (year, month, day) = date(days);
    (1601..=30_827).contains(&year).then(|| SYSTEMTIME {
        wYear: year as u16,
        wMonth: month,
        wDayOfWeek: (days + 4).rem_euclid(7) as u16,
        wDay: day,
        wHour: (rest / 3600) as u16,
        wMinute: (rest / 60 % 60) as u16,
        wSecond: (rest % 60) as u16,
        wMilliseconds: 0,
    })
}

fn seconds(parts: &SYSTEMTIME) -> i64 {
    let day = days(parts.wYear.into(), parts.wMonth.into(), parts.wDay.into());
    let hours = i64::from(parts.wHour) * 3600 + i64::from(parts.wMinute) * 60;
    day * 86_400 + hours + i64::from(parts.wSecond)
}

/// The moment on the local calendar, as the system has it.
fn on_the_wall(seconds: i64) -> Option<SYSTEMTIME> {
    let there = parts(seconds)?;
    let mut here = SYSTEMTIME::default();
    let mut zone = TIME_ZONE_INFORMATION::default();
    // SAFETY: all are live locals of the right type. No zone means the person's own, and the
    // rules of that year are asked for, as they change now and then.
    unsafe {
        GetTimeZoneInformationForYear(there.wYear, None, &raw mut zone).ok()?;
        SystemTimeToTzSpecificLocalTime(Some(&raw const zone), &raw const there, &raw mut here)
            .ok()?;
    }
    Some(here)
}

pub(crate) fn local(at: i64) -> Local {
    let Some(here) = on_the_wall(at) else {
        return Local {
            year: 1970,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            weekday: 3,
            offset: 0,
        };
    };
    Local {
        year: here.wYear.into(),
        month: here.wMonth.into(),
        day: here.wDay.into(),
        hour: here.wHour.into(),
        minute: here.wMinute.into(),
        second: here.wSecond.into(),
        weekday: (u32::from(here.wDayOfWeek) + 6) % 7,
        offset: i32::try_from(seconds(&here) - at).unwrap_or(0),
    }
}

pub(crate) fn from_local(given: [i32; 6]) -> Option<i64> {
    let [year, month, day, hour, minute, second] = given.map(i64::from);
    let wall = days(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second;
    // As far from Greenwich as at that moment, which the first guess is a few hours from.
    let offset = |at: i64| Some(seconds(&on_the_wall(at)?) - at);
    let guess = wall - offset(wall)?;
    Some(wall - offset(guess)?)
}

/// What a call that fills a buffer with text answered: the length with its end, or 0.
fn answer(ask: impl FnOnce(&mut [u16]) -> i32) -> String {
    let mut out = [0; 128];
    let length = usize::try_from(ask(&mut out))
        .unwrap_or(0)
        .saturating_sub(1);
    String::from_utf16_lossy(out.get(..length).unwrap_or_default())
}

/// A word of the person's region.
fn word(which: u32) -> String {
    // SAFETY: no name means the person's own region, and the buffer knows its length.
    answer(|out| unsafe { GetLocaleInfoEx(PCWSTR::null(), which, Some(out)) })
}

fn short_date(at: &SYSTEMTIME) -> String {
    let none = PCWSTR::null();
    // SAFETY: as above; `at` is a live value that the system made.
    answer(|out| unsafe { GetDateFormatEx(none, DATE_SHORTDATE, Some(at), none, Some(out), none) })
}

fn time(at: &SYSTEMTIME) -> String {
    let none = PCWSTR::null();
    // SAFETY: as above.
    answer(|out| unsafe { GetTimeFormatEx(none, TIME_FORMAT_FLAGS(0), Some(at), none, Some(out)) })
}

/// `strftime`, which the C library of the system has too, but ends the program over a pattern it
/// does not know. Here one that is not known stays as it was written.
pub(crate) fn format(seconds: i64, pattern: &str) -> String {
    let Some(at) = on_the_wall(seconds) else {
        return String::new();
    };
    let mut out = String::new();
    let mut letters = pattern.chars();
    while let Some(letter) = letters.next() {
        if letter != '%' {
            out.push(letter);
            continue;
        }
        let mut rest = letters.clone();
        let mut which = rest.next();
        // `%-d` is without a zero in front.
        let bare = which == Some('-');
        if bare {
            which = rest.next();
        }
        match which.and_then(|which| field(&at, seconds, which, bare)) {
            Some(text) => {
                out.push_str(&text);
                letters = rest;
            }
            None => out.push('%'),
        }
    }
    out
}

fn field(at: &SYSTEMTIME, now: i64, which: char, bare: bool) -> Option<String> {
    let two = |number: u16| {
        if bare {
            number.to_string()
        } else {
            format!("{number:02}")
        }
    };
    let day = (u32::from(at.wDayOfWeek) + 6) % 7;
    let month = u32::from(at.wMonth) - 1;
    let of_twelve = (at.wHour + 11) % 12 + 1;
    let part = |pattern: &str| Some(format(now, pattern));
    Some(match which {
        'a' => word(LOCALE_SABBREVDAYNAME1 + day),
        'A' => word(LOCALE_SDAYNAME1 + day),
        'b' | 'h' => word(LOCALE_SABBREVMONTHNAME1 + month),
        'B' => word(LOCALE_SMONTHNAME1 + month),
        'c' => return part("%x %X"),
        'C' => two(at.wYear / 100),
        'd' => two(at.wDay),
        'D' => return part("%m/%d/%y"),
        'e' if bare => at.wDay.to_string(),
        'e' => format!("{:2}", at.wDay),
        'F' => return part("%Y-%m-%d"),
        'H' => two(at.wHour),
        'I' => two(of_twelve),
        'j' => {
            let first = days(at.wYear.into(), 1, 1);
            let day = days(at.wYear.into(), at.wMonth.into(), at.wDay.into()) - first + 1;
            if bare {
                day.to_string()
            } else {
                format!("{day:03}")
            }
        }
        'm' => two(at.wMonth),
        'M' => two(at.wMinute),
        'n' => "\n".into(),
        'p' if at.wHour < 12 => word(LOCALE_S1159),
        'p' => word(LOCALE_S2359),
        'r' => return part("%I:%M:%S %p"),
        'R' => return part("%H:%M"),
        's' => now.to_string(),
        'S' => two(at.wSecond),
        't' => "\t".into(),
        'T' => return part("%H:%M:%S"),
        'u' => (day + 1).to_string(),
        'w' => at.wDayOfWeek.to_string(),
        'x' => short_date(at),
        'X' => time(at),
        'y' => two(at.wYear % 100),
        'Y' => at.wYear.to_string(),
        'z' => {
            let offset = (seconds(at) - now) / 60;
            let sign = if offset < 0 { '-' } else { '+' };
            let offset = offset.abs();
            format!("{sign}{:02}{:02}", offset / 60, offset % 60)
        }
        '%' => "%".into(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_dates_are_each_others_opposite() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2000, 3, 1), 11_017);
        for day in (-200_000..200_000).step_by(17) {
            let (year, month, of_month) = date(day);
            assert_eq!(days(year, month.into(), of_month.into()), day);
        }
        // What is out of range carries over.
        assert_eq!(days(2026, 13, 1), days(2027, 1, 1));
        assert_eq!(days(2026, 1, 0), days(2025, 12, 31));
    }

    #[test]
    fn patterns_are_written_as_everywhere() {
        let at = from_local([2026, 3, 5, 14, 7, 9]).unwrap();
        let is = |pattern: &str, text: &str| assert_eq!(format(at, pattern), text, "{pattern}");
        is("%Y-%m-%d %H:%M:%S", "2026-03-05 14:07:09");
        is("%-d.%-m.%y %I", "5.3.26 02");
        is("%e %j %u %w %%", " 5 064 4 4 %");
        // The C library would end the program over these.
        is("%", "%");
        is("%Q %-", "%Q %-");
        assert!(!format(at, "%x|%X|%a|%B|%p").split('|').any(str::is_empty));
    }
}
