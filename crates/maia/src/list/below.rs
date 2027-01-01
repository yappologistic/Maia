//! A name below its picture as Finder writes it: in two lines at most. The first ends after a word
//! that it has room for, or within a word that is longer than a line. What is too long for the
//! second loses letters in its middle, so that the ending of a file is always seen.

use maia_ui::Inks;
use rune::{Align, El, TextStyle};

/// `name` with what was found in it, its letters at `places`, in up to `lines` lines that are `room`
/// points wide.
pub(super) fn below(
    (name, places): &(String, Vec<usize>),
    room: f32,
    lines: usize,
    font: TextStyle,
    inks: Inks,
) -> El {
    let wide = |words: &str| rune::text::measure(words, &[], font, None).0;
    let end = if lines > 1 {
        first_end(name, room, wide)
    } else {
        name.len()
    };
    let (first, second) = name.split_at_checked(end).unwrap_or((name, ""));
    let letters = first.chars().count();
    let one = |words: &str, places: Vec<usize>| {
        maia_ui::found(words, &places, font, inks)
            .truncate_middle()
            .max_w(room)
            .align(Align::Center)
    };
    if second.is_empty() {
        return one(name, places.clone());
    }
    let in_first = places.iter().copied().filter(|at| *at < letters);
    let in_second = places.iter().filter_map(|at| at.checked_sub(letters));
    rune::col()
        .items_center()
        .min_w(0.0)
        .child(one(first, in_first.collect()))
        .child(one(second, in_second.collect()))
}

/// Where the second line of `name` begins in its bytes; its end when it needs none.
fn first_end(name: &str, room: f32, wide: impl Fn(&str) -> f32) -> usize {
    if wide(name) <= room {
        return name.len();
    }
    let fits = |end: &usize| {
        let line = name.get(..*end).unwrap_or_default();
        wide(line.trim_end_matches(' ')) <= room
    };
    let ends = || {
        name.char_indices()
            .map(|(at, letter)| (at + letter.len_utf8(), letter))
    };
    let words = ends().filter(|(_, letter)| matches!(letter, ' ' | '-' | '\u{2e80}'..='\u{ffdc}'));
    let word = words.map(|(end, _)| end).take_while(fits).last();
    if let Some(end) = word {
        return end;
    }
    let after = |end: usize| name.get(end..).and_then(|rest| rest.chars().next());
    let letters = ends().filter(|(end, letter)| {
        // A letter and the marks on it stay together, as do the parts of one sign.
        *letter != '\u{200d}' && after(*end).is_none_or(|next| !is_mark(next))
    });
    let mut letters = letters.map(|(end, _)| end);
    let least = letters.next().unwrap_or(name.len());
    letters.take_while(fits).last().unwrap_or(least)
}

/// Whether it belongs to the letter before it.
const fn is_mark(letter: char) -> bool {
    matches!(letter, '\u{300}'..='\u{36f}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines of `name` where each letter is 7 points wide.
    fn lines(name: &str, room: f32) -> (&str, &str) {
        let wide = |words: &str| words.chars().count() as f32 * 7.0;
        name.split_at(first_end(name, room, wide))
    }

    /// The names and where Finder of macOS 26 breaks them.
    #[test]
    fn names_are_broken_as_in_finder() {
        for (name, both) in [
            ("Plan.docx", ("Plan.docx", "")),
            ("Budget for 2027.xlsx", ("Budget for ", "2027.xlsx")),
            (
                "Autumn hills in the morning.jpg",
                ("Autumn hills ", "in the morning.jpg"),
            ),
            ("IMG_20260309_140522.jpeg", ("IMG_20260309_1", "40522.jpeg")),
            (
                "Presentation-with-hyphens.key",
                ("Presentation-", "with-hyphens.key"),
            ),
            (
                "a_very_long_name_with_it.txt",
                ("a_very_long_na", "me_with_it.txt"),
            ),
        ] {
            assert_eq!(lines(name, 100.0), both);
        }
    }

    #[test]
    fn a_letter_keeps_its_marks_and_a_line_has_one_at_least() {
        assert_eq!(lines("aaae\u{301}bcd", 28.0), ("aaa", "e\u{301}bcd"));
        assert_eq!(lines("abc", 1.0), ("a", "bc"));
        assert_eq!(lines("\u{5c71}\u{5ddd}\u{6d77}", 14.0).0.chars().count(), 2);
    }
}
