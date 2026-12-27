//! Authors and times as a history shows them: initials, colours, ages in few letters.

/// How many colours authors are told apart by.
pub const HUES: usize = 10;

/// One or two letters for an author's circle: the first letters of the first and last word.
pub fn initials(name: &str) -> String {
    let words: Vec<char> = name
        .split(|c: char| c.is_whitespace() || matches!(c, '.' | '_' | '-' | '@'))
        .filter_map(|word| word.chars().next().filter(|c| c.is_alphanumeric()))
        .collect();
    let ends: &[char] = match *words.as_slice() {
        [] => return "?".into(),
        [one] => &[one],
        [first, .., last] => &[first, last],
    };
    ends.iter().flat_map(|c| c.to_uppercase()).collect()
}

/// Which of the [`HUES`] colours a person has. Their address decides, or their name when there
/// is none, so the same person keeps it everywhere.
pub fn hue(email: &str, name: &str) -> usize {
    let known_by = if email.trim().is_empty() { name } else { email };
    // FNV-1a, which spreads short texts well and is the same on every run.
    let hash = known_by
        .trim()
        .to_lowercase()
        .bytes()
        .fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
    hash as usize % HUES
}

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// From the longest: seconds, the word, the letters.
const UNITS: [(i64, &str, &str); 6] = [
    (365 * DAY, "year", "y"),
    (30 * DAY, "month", "mo"),
    (7 * DAY, "week", "w"),
    (DAY, "day", "d"),
    (HOUR, "hour", "h"),
    (MINUTE, "minute", "m"),
];

/// How long ago, as the largest unit that fits; `None` for less than a minute, and for a time
/// that is still to come.
fn age(at: i64, now: i64) -> Option<(i64, &'static str, &'static str)> {
    let ago = now.saturating_sub(at);
    let &(seconds, word, letters) = UNITS.iter().find(|unit| ago >= unit.0)?;
    Some((ago / seconds, word, letters))
}

/// "3 days ago", "2 weeks ago", "just now"
pub fn ago(at: i64, now: i64) -> String {
    match age(at, now) {
        Some((1, word, _)) => format!("1 {word} ago"),
        Some((n, word, _)) => format!("{n} {word}s ago"),
        None => "just now".into(),
    }
}

/// The same in the fewest letters: "3d", "2w", "6mo", "now"
pub fn short_ago(at: i64, now: i64) -> String {
    age(at, now).map_or_else(|| "now".into(), |(n, _, letters)| format!("{n}{letters}"))
}

/// How old something is on a scale that a colour can follow: 0 for today, 1 for five years and
/// more, with this week's work far from last year's.
pub fn faded(at: i64, now: i64) -> f32 {
    const OLDEST: f32 = 5.0 * 365.0;
    let days = now.saturating_sub(at).max(0) as f32 / DAY as f32;
    (days.ln_1p() / OLDEST.ln_1p()).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_are_of_the_first_and_last_word() {
        for (name, letters) in [
            ("Ada Lovelace", "AL"),
            ("ada", "A"),
            ("grace.m.hopper", "GH"),
            ("\u{e9}mile zola", "\u{c9}Z"),
            ("(bot) x", "X"),
            ("", "?"),
            ("---", "?"),
        ] {
            assert_eq!(initials(name), letters, "{name}");
        }
    }

    #[test]
    fn a_person_keeps_their_colour() {
        assert_eq!(hue("ada@example.invalid", "Ada"), 8);
        assert_eq!(hue(" ADA@example.invalid", "Someone"), 8);
        assert_eq!(hue("", "grace"), hue("  ", "Grace"));
        assert_eq!(hue("grace@example.invalid", ""), 0);
        assert_eq!(hue("linus@example.invalid", ""), 9);
    }

    #[test]
    fn ages_are_said_in_the_largest_unit() {
        let now = 2_000_000_000;
        for (age, long, short) in [
            (-50, "just now", "now"),
            (59, "just now", "now"),
            (60, "1 minute ago", "1m"),
            (7200, "2 hours ago", "2h"),
            (6 * DAY, "6 days ago", "6d"),
            (15 * DAY, "2 weeks ago", "2w"),
            (31 * DAY, "1 month ago", "1mo"),
            (800 * DAY, "2 years ago", "2y"),
        ] {
            assert_eq!(ago(now - age, now), long);
            assert_eq!(short_ago(now - age, now), short);
        }
        assert_eq!(short_ago(i64::MIN, now), "292471208677y");
    }

    #[test]
    fn colours_fade_with_age() {
        let now = 2_000_000_000;
        let at = |days: i64| faded(now - days * DAY, now);
        assert!(at(-3) == 0.0 && at(0) == 0.0);
        assert!(at(7) < at(30) && at(30) < at(400) && at(400) < 1.0);
        assert!((at(20_000) - 1.0).abs() < f32::EPSILON);
    }
}
