//! Text in a fixed-width font: how many columns a character takes, and finding a few words in
//! a lot of it.

use std::borrow::Cow;

use memchr::memmem;
use unicode_width::UnicodeWidthChar;

/// Columns `c` takes: two for East Asian wide characters and emoji, none for what is drawn with
/// the character before it (combining marks, joiners), one for the rest. This is what programs
/// in a terminal count with too.
pub fn columns(c: char) -> usize {
    if c.is_ascii() {
        1
    } else {
        c.width().unwrap_or(1)
    }
}

/// Columns a whole string takes.
pub fn columns_of(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        text.chars().map(columns).sum()
    }
}

/// Whether `mark` is not seen itself and only turns the direction of the text around it. It can
/// have a name end in "gpj" that ends in "exe". Letters of a script that goes from right to left
/// need none of them.
pub fn turns(mark: char) -> bool {
    matches!(
        mark,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

/// The number of a letter that is not to be shown as itself: `<U+202E>`.
pub fn named(letter: char) -> String {
    format!("<U+{:04X}>", u32::from(letter))
}

/// `text` with every letter that is `odd` written out by its number.
pub fn spelled(text: Cow<'_, str>, odd: impl Fn(char) -> bool) -> Cow<'_, str> {
    if !text.contains(&odd) {
        return text;
    }
    let written = |letter| {
        if odd(letter) {
            named(letter)
        } else {
            letter.to_string()
        }
    };
    text.chars().map(written).collect::<String>().into()
}

/// The number of `letter`, to be shown in its place.
pub fn named(letter: char) -> String {
    format!("<U+{:04X}>", u32::from(letter))
}

/// What is searched for. ASCII letters match in either case, unless it was asked to be exact.
#[derive(Clone, Debug)]
pub struct Needle {
    bytes: Vec<u8>,
    how: How,
}

#[derive(Clone, Debug)]
enum How {
    Exact(Box<memmem::Finder<'static>>),
    /// Where its least common byte is. Looking for that one first skips the most text.
    AnyCase(usize),
}

impl Needle {
    /// The needle for `query`; `None` when it is empty.
    pub fn new(query: &[u8], exact: bool) -> Option<Self> {
        if query.is_empty() {
            return None;
        }
        if exact || !query.iter().any(u8::is_ascii_alphabetic) {
            let finder = Box::new(memmem::Finder::new(query).into_owned());
            return Some(Self {
                bytes: query.to_vec(),
                how: How::Exact(finder),
            });
        }
        let rarest = (0..query.len()).min_by_key(|&at| query.get(at).map(|&b| commonness(b)));
        let how = How::AnyCase(rarest.unwrap_or(0));
        Some(Self {
            bytes: query.to_ascii_lowercase(),
            how,
        })
    }

    /// The needle for what a person typed: a capital letter in it makes case matter.
    pub fn typed(query: &str) -> Option<Self> {
        Self::new(query.as_bytes(), query.chars().any(char::is_uppercase))
    }

    /// Its length in bytes, which is also that of every match.
    #[expect(clippy::len_without_is_empty, reason = "a needle is never empty")]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Where it first occurs in `hay`.
    pub fn find(&self, hay: &[u8]) -> Option<usize> {
        let rare_at = match &self.how {
            How::Exact(finder) => return finder.find(hay),
            How::AnyCase(rare_at) => *rare_at,
        };
        let rare = *self.bytes.get(rare_at)?;
        let mut from = rare_at;
        loop {
            let rest = hay.get(from..)?;
            let at = from + memchr::memchr2(rare, rare.to_ascii_uppercase(), rest)?;
            let start = at - rare_at;
            let window = hay.get(start..start + self.bytes.len())?;
            if window.eq_ignore_ascii_case(&self.bytes) {
                return Some(start);
            }
            from = at + 1;
        }
    }

    /// Where it occurs in `hay`, first to last, none over another.
    pub fn find_all<'a>(&'a self, hay: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
        let mut from = 0;
        std::iter::from_fn(move || {
            let at = from + self.find(hay.get(from..)?)?;
            from = at + self.len();
            Some(at)
        })
    }
}

/// Roughly how often a byte is met in text and code; only the order matters.
fn commonness(byte: u8) -> u8 {
    const LETTERS: &[u8] = b"zqjxkvwybgpfmuhdclrsniaote";
    match byte.to_ascii_lowercase() {
        b' ' | b'\n' => 60,
        b'0'..=b'9' => 25,
        letter @ b'a'..=b'z' => {
            let rank = LETTERS.iter().position(|&l| l == letter).unwrap_or(0);
            10 + rank as u8
        }
        b'.' | b',' | b'-' | b'_' | b'/' | b'"' | b'=' | b'(' | b')' | b':' => 22,
        _ => 5,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_those_a_terminal_counts() {
        for (c, wide) in [
            ('a', 1),
            ('é', 1),
            ('漢', 2),
            ('🚀', 2),
            ('\u{301}', 0),
            ('\u{200d}', 0),
            ('│', 1),
            ('\u{e0a0}', 1),
            ('\t', 1),
        ] {
            assert_eq!(columns(c), wide, "{c:?}");
        }
        assert_eq!((columns_of("abc"), columns_of("e\u{301}漢")), (3, 3));
    }

    /// Every query against every text, compared with the plain way of looking.
    #[test]
    fn it_finds_what_a_slow_search_finds() {
        let texts = [
            "",
            "a",
            "Beta beta BETA",
            "aaaa",
            "xéÉx É",
            "a-b_c a-B_C",
            "zebra Zebra zZz",
            "eeeeeeez",
        ];
        for text in texts {
            for query in [
                "a", "aa", "beta", "Beta", "é", "b_c", "z", "Z", "zz", "eez", " ", "-",
            ] {
                for exact in [false, true] {
                    let same = |window: &[u8]| {
                        if exact {
                            window == query.as_bytes()
                        } else {
                            window.eq_ignore_ascii_case(query.as_bytes())
                        }
                    };
                    let (mut slow, mut at) = (vec![], 0);
                    while let Some(window) = text.as_bytes().get(at..at + query.len()) {
                        let hit = same(window);
                        if hit {
                            slow.push(at);
                        }
                        at += if hit { query.len() } else { 1 };
                    }
                    let needle = Needle::new(query.as_bytes(), exact).unwrap();
                    assert_eq!(
                        needle.find_all(text.as_bytes()).collect::<Vec<_>>(),
                        slow,
                        "{query:?} in {text:?}, exact {exact}"
                    );
                }
            }
        }
        assert!(Needle::typed("").is_none());
        assert_eq!(Needle::typed("Beta").unwrap().find(b"beta Beta"), Some(5));
        assert_eq!(Needle::typed("beta").unwrap().find(b"x BETA"), Some(2));
    }
}
