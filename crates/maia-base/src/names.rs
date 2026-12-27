//! File names: how they sort, and what their extension is.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::ffi::{OsStr, OsString};

use crate::sys::places;
use crate::text::{spelled, turns};

/// The name that `bytes` are, as [`std::ffi::OsStr::as_encoded_bytes`] gives them: any at all on
/// Linux and macOS, UTF-8 and a little more on Windows. Every name comes back from its bytes.
pub fn from_bytes(bytes: Vec<u8>) -> OsString {
    crate::sys::disk::name(bytes)
}

/// `name` with a letter and the signs over it as one letter, as nearly everybody writes it. macOS
/// takes both for the same name, and has files with either.
pub fn composed(name: &[u8]) -> Cow<'_, [u8]> {
    crate::sys::letters::composed(name)
}

/// `name` as text to read and to search in: [`composed`], and with a sign for what is no text.
pub fn text(name: &[u8]) -> Cow<'_, str> {
    match composed(name) {
        Cow::Borrowed(name) => String::from_utf8_lossy(name),
        Cow::Owned(name) => String::from_utf8_lossy(&name).into_owned().into(),
    }
}

/// The name that `bytes` already are. `None` when no name of this system has such bytes, which
/// can only be when they come from elsewhere, such as an archive.
pub fn borrowed(bytes: &[u8]) -> Option<&OsStr> {
    crate::sys::disk::borrowed(bytes)
}

/// The name that `bytes` are or, when they are none, the closest one there is.
pub fn os(bytes: &[u8]) -> Cow<'_, OsStr> {
    borrowed(bytes).map_or_else(|| from_bytes(bytes.to_vec()).into(), Cow::Borrowed)
}

/// What the names of our own work in progress end in; they begin with a dot.
pub const PART: &str = ".maia-part";

/// Whether something is called as our own work in progress is.
pub fn is_part(name: &[u8]) -> bool {
    name.first() == Some(&b'.') && name.ends_with(PART.as_bytes())
}

/// Whether a name is not to be shown: the system takes it for hidden, or it is work in progress.
pub fn is_hidden(name: &[u8]) -> bool {
    name.first() == Some(&b'.') && (crate::can::DOTS_HIDE || is_part(name))
}

/// Why nothing here can be called by a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// It has this in it, which stands for something else in a path.
    Letter(char),
    /// It ends in a dot or a space, which most programs here leave out, and then find nothing.
    End,
    /// The system has this name for a device.
    Device,
    /// No disk takes one as long.
    Length,
}

impl std::fmt::Display for Unfit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Letter(letter) if letter.is_control() => {
                f.write_str("A name can't have a letter in it that is not seen")
            }
            Self::Letter(letter) => write!(f, "A name can't have “{letter}” in it"),
            Self::End => f.write_str("A name can't end in a dot or a space"),
            Self::Device => f.write_str("The system keeps this name for itself"),
            Self::Length => f.write_str("That name is too long"),
        }
    }
}

impl std::error::Error for Unfit {}

/// What keeps `name` from being the name of a file on this system. One that is there already may
/// have such a name all the same: another system wrote it.
pub fn unfit(name: &OsStr) -> Option<Unfit> {
    crate::sys::disk::unfit(name)
}

/// The name or the path of a file as it is shown to be read. What is not seen in it is written
/// out: what turns text round, ends a line or is no letter at all. Only for the eyes: what is
/// typed over, compared or copied is the name as it is.
pub fn shown(name: impl AsRef<OsStr>) -> String {
    let ends_line = |letter| matches!(letter, '\u{2028}' | '\u{2029}');
    let odd = |letter: char| letter.is_control() || turns(letter) || ends_line(letter);
    spelled(name.as_ref().to_string_lossy(), odd).into_owned()
}

/// `text` in quotes, as one word of a shell. Every shell takes it for what it is: fish gives a
/// backslash a meaning within the quotes too, so none is left there.
pub fn shell_word(text: &str) -> String {
    let mut word = String::with_capacity(text.len() + 2);
    word.push('\'');
    for letter in text.chars() {
        match letter {
            '\'' => word.push_str(r"'\''"),
            '\\' => word.push_str(r"'\\'"),
            letter => word.push(letter),
        }
    }
    word.push('\'');
    word
}

/// `path` in quotes, as the shells of this system take it.
pub fn quote_path(path: &str) -> String {
    places::quote(path)
}

/// `path` as the shells of this system take it, in quotes only when something in it would mean
/// something there.
pub fn path_word(path: &str) -> String {
    let speaks = |c: char| c.is_whitespace() || c.is_control() || places::SPEAKS.contains(c);
    if path.contains(speaks) {
        quote_path(path)
    } else {
        path.to_owned()
    }
}

/// Where the extension of `name` starts, without its dot; the length when it has none.
/// A leading dot hides a file, it does not begin an extension: `.bashrc` has none.
pub fn extension_at(name: &[u8]) -> usize {
    match name.iter().rposition(|&b| b == b'.') {
        Some(at) if at > 0 => at + 1,
        _ => name.len(),
    }
}

/// Where a number goes that tells `name` from one like it: before the extension, and for a
/// compressed tar before both, as "photos.tar (1).gz" would be no tar any more. At the end of a
/// name without one.
pub fn number_at(name: &[u8]) -> usize {
    let extension = extension_at(name);
    if extension == name.len() {
        return extension;
    }
    let (stem, _) = name.split_at(extension - 1);
    match stem.len().checked_sub(4) {
        Some(at) if at > 0 && stem.split_at(at).1.eq_ignore_ascii_case(b".tar") => at,
        _ => stem.len(),
    }
}

/// Names in the order a person expects: digits as numbers (`page 9` before `page 10`), case
/// and leading zeros only to settle a tie.
///
/// A total order over any bytes, so a sort never sees a contradiction.
pub fn natural(a: &[u8], b: &[u8]) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        return natural_folded(a, b, |b| b.to_ascii_lowercase()).then_with(|| a.cmp(b));
    }
    let fold = |s: &[u8]| String::from_utf8_lossy(s).to_lowercase();
    natural_folded(fold(a).as_bytes(), fold(b).as_bytes(), |b| b).then_with(|| a.cmp(b))
}

/// The first letters of a name as a number that compares as [`natural`] does. Names with the same
/// number have to be compared themselves; most in a folder differ early enough.
pub fn natural_start(name: &[u8]) -> u128 {
    let folded;
    let mut rest = name;
    if !name.is_ascii() {
        folded = String::from_utf8_lossy(name).to_lowercase().into_bytes();
        rest = &folded;
    }
    let mut start = [0; 16];
    let mut slots = start.iter_mut();
    let mut put = |byte: u8| slots.next().map(|slot| *slot = byte).is_some();
    while let Some((&byte, after)) = rest.split_first() {
        if !byte.is_ascii_digit() {
            rest = after;
            if !put(byte.to_ascii_lowercase()) {
                break;
            }
            continue;
        }
        // Of two numbers the one with more digits is larger, so their count goes first. A digit
        // before it keeps its place among other letters.
        let (digits, after) = number(rest);
        rest = after;
        let count = u8::try_from(digits.len()).unwrap_or(u8::MAX);
        if !(put(b'0') && put(count)) || count == u8::MAX || !digits.iter().all(|&b| put(b)) {
            break;
        }
    }
    u128::from_be_bytes(start)
}

fn natural_folded(mut a: &[u8], mut b: &[u8], fold: impl Fn(u8) -> u8) -> Ordering {
    loop {
        match (a.split_first(), b.split_first()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some((x, rest_a)), Some((y, rest_b))) => {
                if x.is_ascii_digit() && y.is_ascii_digit() {
                    let (number_a, after_a) = number(a);
                    let (number_b, after_b) = number(b);
                    let order = number_a
                        .len()
                        .cmp(&number_b.len())
                        .then_with(|| number_a.cmp(number_b));
                    if order != Ordering::Equal {
                        return order;
                    }
                    (a, b) = (after_a, after_b);
                } else {
                    let order = fold(*x).cmp(&fold(*y));
                    if order != Ordering::Equal {
                        return order;
                    }
                    (a, b) = (rest_a, rest_b);
                }
            }
        }
    }
}

/// The digits `s` starts with, without leading zeros, and what follows them.
fn number(s: &[u8]) -> (&[u8], &[u8]) {
    let end = s
        .iter()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(s.len());
    let (digits, rest) = s.split_at(end);
    let start = digits
        .iter()
        .position(|&b| b != b'0')
        .unwrap_or(digits.len());
    (digits.split_at(start).1, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_seen_in_a_name_is_written_out() {
        for (name, read) in [
            ("photo\u{202e}gpj.exe", "photo<U+202E>gpj.exe"),
            ("a\nb\u{7}\u{2028}", "a<U+000A>b<U+0007><U+2028>"),
            (
                "\u{61c}\u{200e}\u{200f}\u{2069}",
                "<U+061C><U+200E><U+200F><U+2069>",
            ),
            ("حساب.txt", "حساب.txt"),
            // Joins the letters of one picture, and of some scripts.
            (
                "👩\u{200d}💻 می\u{200c}خواهم",
                "👩\u{200d}💻 می\u{200c}خواهم",
            ),
            ("Café 2.txt", "Café 2.txt"),
        ] {
            assert_eq!(shown(name), read);
        }
    }

    #[test]
    fn a_number_goes_before_all_that_says_what_it_is() {
        for (name, stem) in [
            ("a.txt", "a"),
            ("a.tar.gz", "a"),
            ("a.b.TAR.zst", "a.b"),
            ("a.tar", "a"),
            (".tar.gz", ".tar"),
            ("guitar.gz", "guitar"),
            (".bashrc", ".bashrc"),
            ("folder", "folder"),
            ("", ""),
        ] {
            assert_eq!(number_at(name.as_bytes()), stem.len(), "{name}");
        }
    }

    fn sorted(mut names: Vec<&str>) -> Vec<&str> {
        names.sort_by(|a, b| natural(a.as_bytes(), b.as_bytes()));
        names
    }

    #[test]
    fn numbers_count_as_numbers() {
        assert_eq!(
            sorted(vec!["page 10", "page 9", "Page 1", "page 010", "page"]),
            ["page", "Page 1", "page 9", "page 010", "page 10"]
        );
        assert_eq!(
            sorted(vec![
                "99999999999999999999999",
                "100000000000000000000000",
                "2"
            ]),
            ["2", "99999999999999999999999", "100000000000000000000000"]
        );
    }

    #[test]
    fn case_only_settles_a_tie_in_any_script() {
        assert_eq!(sorted(vec!["b", "A", "a", "B"]), ["A", "a", "B", "b"]);
        assert_eq!(sorted(vec!["Éa", "éb", "éa"]), ["Éa", "éa", "éb"]);
    }

    #[test]
    fn the_order_never_contradicts_itself() {
        let names: Vec<Vec<u8>> = [
            "",
            "0",
            "00",
            "a0",
            "a00",
            "a1",
            "A1",
            "a01",
            "é1",
            "É01",
            "a\u{0}",
            "a\u{0}b",
            "a:",
            "a/",
            "a10",
            "a9z",
            "a9",
            "a99999999999999999999",
            "a100000000000000000000",
            "a long name one",
            "a long name one 2",
            "a long name one 10",
        ]
        .iter()
        .map(|s| s.as_bytes().to_vec())
        .chain([vec![0xff, b'1'], vec![0xff, b'0', b'1']])
        .collect();
        for a in &names {
            for b in &names {
                let starts = natural_start(a).cmp(&natural_start(b));
                assert!(starts.is_eq() || starts == natural(a, b), "{a:?} {b:?}");
                assert_eq!(natural(a, b), natural(b, a).reverse());
                assert_eq!(natural(a, b) == Ordering::Equal, a == b);
                for c in &names {
                    if natural(a, b).is_lt() && natural(b, c).is_lt() {
                        assert!(natural(a, c).is_lt(), "{a:?} {b:?} {c:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_name_that_cannot_be_is_told() {
        for name in ["a", "a.txt", ".hidden", "é ñ", "console", "com", "a b.c"] {
            assert_eq!(unfit(OsStr::new(name)), None, "{name}");
        }
        assert_eq!(unfit(OsStr::new("a/b")), Some(Unfit::Letter('/')));
        assert_eq!(unfit(OsStr::new("a\0")), Some(Unfit::Letter('\0')));
        assert_eq!(unfit(OsStr::new(&"x".repeat(255))), None);
        assert_eq!(unfit(OsStr::new(&"x".repeat(256))), Some(Unfit::Length));
    }

    #[test]
    fn letters_are_one_where_the_system_has_them_in_pieces() {
        let pieces = "u\u{308}ber.txt".as_bytes();
        let expected = if cfg!(target_os = "macos") {
            "\u{fc}ber.txt".as_bytes()
        } else {
            pieces
        };
        assert_eq!(*composed(pieces), *expected);
        assert_eq!(text(pieces).as_bytes(), expected);
        assert_eq!(text(b"caf\xe9"), "caf\u{fffd}");
        for name in [&b"plain"[..], "\u{fc}ber".as_bytes(), b"caf\xe9", b""] {
            assert_eq!(*composed(name), *name);
        }
    }

    #[test]
    fn a_leading_dot_is_no_extension() {
        let ext = |s: &str| s.split_at(extension_at(s.as_bytes())).1.to_owned();
        assert_eq!(ext("a.tar.gz"), "gz");
        assert_eq!(ext(".bashrc"), "");
        assert_eq!(ext(".config.json"), "json");
        assert_eq!(ext("Makefile"), "");
    }

    #[test]
    fn a_word_is_the_same_in_every_shell() {
        assert_eq!(shell_word("a b"), "'a b'");
        assert_eq!(shell_word("it's"), r"'it'\''s'");
        assert_eq!(shell_word(r"a\b"), r"'a'\\'b'");
        // Without its backslash within the quotes, fish finds no quote in there that ends them.
        let word = shell_word(r"x\'; touch gone; #");
        assert_eq!(word, r"'x'\\''\''; touch gone; #'");
    }

    #[test]
    fn work_in_progress_is_hidden_on_every_system() {
        assert!(is_hidden(b".film.mkv.1a-2.maia-part"));
        assert_eq!(is_hidden(b".film.mkv"), crate::can::DOTS_HIDE);
        assert!(!is_hidden(b"film.maia-part") && !is_hidden(b"film.mkv") && !is_hidden(b""));
    }
}
