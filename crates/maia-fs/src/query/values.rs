//! Sizes, ages and dates as they are typed in a condition.

use maia_base::time;

const DAY: i64 = 86_400;

/// "100M", "1.5g", "20kb", "0" in bytes; in thousands, like the sizes shown.
pub fn size(typed: &str) -> Option<i64> {
    let typed = typed.to_ascii_lowercase();
    let digits = typed
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(typed.len());
    let (number, unit) = typed.split_at(digits);
    let number: f64 = number.parse().ok()?;
    let unit = match unit.trim_end_matches(['b', 'i']) {
        "" => 1.0,
        "k" => 1e3,
        "m" => 1e6,
        "g" => 1e9,
        "t" => 1e12,
        _ => return None,
    };
    Some((number * unit).round() as i64)
}

/// "30min", "12h", "7d", "2w", "3mo", "1y" in seconds.
pub(super) fn age(typed: &str) -> Option<i64> {
    let digits = typed
        .find(|c: char| !c.is_ascii_digit())
        .filter(|&at| at > 0)?;
    let (number, unit) = typed.split_at(digits);
    let unit = match unit.to_ascii_lowercase().as_str() {
        "min" => 60,
        "h" => 3_600,
        "d" => DAY,
        "w" => 7 * DAY,
        "mo" => 30 * DAY,
        "y" => 365 * DAY,
        _ => return None,
    };
    number.parse::<i64>().ok()?.checked_mul(unit)
}

/// A local day, month or year ("2026-10-14", "2026-10", "2026", "today", "yesterday") as the
/// seconds from its start to the next one's.
pub(super) fn span(typed: &str, now: i64) -> Option<(i64, i64)> {
    let start = |year, month, day| time::from_local(year, month, day, 0, 0, 0);
    // The calendar carries a 13th month or a 32nd day over, and knows days of 23 and 25 hours.
    let day = |year, month, day| Some((start(year, month, day)?, start(year, month, day + 1)?));
    let near = |ago: i32| {
        let today = time::local(now);
        day(today.year, today.month as i32, today.day as i32 - ago)
    };
    match typed.to_ascii_lowercase().as_str() {
        "today" => return near(0),
        "yesterday" => return near(1),
        _ => {}
    }
    let parts: Vec<i32> = typed
        .split('-')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    match *parts {
        [year] if typed.len() == 4 => Some((start(year, 1, 1)?, start(year + 1, 1, 1)?)),
        [year, month @ 1..=12] => Some((start(year, month, 1)?, start(year, month + 1, 1)?)),
        [year, month @ 1..=12, date @ 1..=31] => day(year, month, date),
        _ => None,
    }
}

/// When something typed as a date begins and ends, for a search of the history. An age is the one
/// moment that long ago, and the flag says it was one.
pub fn bounds(typed: &str, now: i64) -> Option<(i64, i64, bool)> {
    match age(typed) {
        Some(age) => Some((now - age, now - age, true)),
        None => span(typed, now).map(|(from, to)| (from, to, false)),
    }
}
