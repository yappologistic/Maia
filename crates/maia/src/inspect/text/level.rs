//! What a line of a log says about itself: when it was written and how much it matters.

/// Letters at the start of a line that are looked at for its level.
const SEARCHED: usize = 160;

/// How much a line matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Level {
    Bad,
    Warning,
    Usual,
    Detail,
}

/// What is known about a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Said {
    pub level: Level,
    /// Bytes at its start that say when it was written.
    pub time: usize,
}

/// Looks at a line as it is shown.
pub(super) fn of(line: &str) -> Said {
    let start = line
        .get(..line.floor_char_boundary(SEARCHED))
        .unwrap_or(line);
    let mut words = start.split(|letter: char| !letter.is_ascii_alphanumeric());
    let level = words.find_map(level).unwrap_or(Level::Usual);
    Said {
        level,
        time: time(line),
    }
}

/// The level that a word names. Within a sentence they are written small, so only a word in
/// capitals counts, or one in brackets as `[error]`, which is seen as a word of its own.
fn level(word: &str) -> Option<Level> {
    Some(match word {
        "ERROR" | "ERR" | "FATAL" | "CRITICAL" | "CRIT" | "PANIC" | "ALERT" | "EMERG"
        | "SEVERE" | "error" | "fatal" | "critical" => Level::Bad,
        "WARN" | "WARNING" | "warn" | "warning" => Level::Warning,
        "INFO" | "NOTICE" | "info" | "notice" => Level::Usual,
        "DEBUG" | "TRACE" | "VERBOSE" | "debug" | "trace" => Level::Detail,
        _ => return None,
    })
}

/// The bytes of a time at the start of a line: digits and the marks between them, as in
/// `2026-03-04T09:00:00.123Z`, `[09:00:00]` or `Mar  4 09:00:00`.
fn time(line: &str) -> usize {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = line.get(..3).is_some_and(|word| MONTHS.contains(&word));
    let from = if month { 3 } else { 0 };
    let rest = line.get(from..).unwrap_or_default();
    let is_mark = |letter: char| letter.is_ascii_digit() || "-:.,/+ []TZ".contains(letter);
    let end = rest.find(|letter| !is_mark(letter)).unwrap_or(rest.len());
    let found = rest.get(..end).unwrap_or_default();
    // Fewer digits are a number and no time.
    let is_time = found.contains(':') && found.bytes().filter(u8::is_ascii_digit).count() >= 6;
    if is_time {
        from + found.trim_end_matches([' ', '[', 'T']).len()
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(line: &str) -> (Level, &str) {
        let said = of(line);
        (said.level, line.get(..said.time).unwrap())
    }

    #[test]
    fn a_line_says_when_it_was_written_and_how_much_it_matters() {
        let day = "2026-03-04T09:00:01.250Z ERROR cannot reach it";
        assert_eq!(said(day), (Level::Bad, "2026-03-04T09:00:01.250Z"));
        let short = "[09:00:01] [warn] slow";
        assert_eq!(said(short), (Level::Warning, "[09:00:01]"));
        let old = "Mar  4 09:00:01 host sshd[12]: closed";
        assert_eq!(said(old), (Level::Usual, "Mar  4 09:00:01"));
        assert_eq!(said("DEBUG: 12 of 40 done"), (Level::Detail, ""));
        // What only holds such words within others is a line as any.
        assert_eq!(said("12 ERRORS_LEFT"), (Level::Usual, ""));
        assert_eq!(said(&"ü".repeat(200)), (Level::Usual, ""));
        assert_eq!(said(""), (Level::Usual, ""));
    }
}
