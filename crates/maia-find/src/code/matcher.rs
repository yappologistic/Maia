use std::borrow::Cow;

use memchr::memmem;
use regex_lite::Regex;

use super::lines::TODO_TAGS;
use super::literals;

/// A match: the bytes where it begins and ends.
pub type Span = (usize, usize);

/// Finds one piece of literal text.
#[derive(Debug)]
enum Needle {
    Exact(Box<memmem::Finder<'static>>),
    /// Any case of its ASCII letters.
    Folded(Folded),
}

/// Looks for the rarest letter of the text in both cases, and compares the rest around it.
#[derive(Debug)]
struct Folded {
    /// In small letters.
    text: Vec<u8>,
    /// Where in `text` its rarest byte is, and that byte in both cases.
    rare: usize,
    small: u8,
    large: u8,
}

impl Folded {
    fn new(text: &str) -> Self {
        let text = text.to_ascii_lowercase().into_bytes();
        let (rare, small) = text
            .iter()
            .copied()
            .enumerate()
            .min_by_key(|&(_, byte)| common(byte))
            .unwrap_or_default();
        Self {
            text,
            rare,
            small,
            large: small.to_ascii_uppercase(),
        }
    }

    fn find(&self, hay: &[u8], from: usize) -> Option<usize> {
        let mut at = from + self.rare;
        loop {
            let rest = hay.get(at..)?;
            let found = if self.small == self.large {
                memchr::memchr(self.small, rest)?
            } else {
                memchr::memchr2(self.small, self.large, rest)?
            };
            let start = at + found - self.rare;
            let here = hay.get(start..start + self.text.len())?;
            if here.eq_ignore_ascii_case(&self.text) {
                return Some(start);
            }
            at += found + 1;
        }
    }
}

/// How common a byte is in code and prose, the rarest first.
fn common(byte: u8) -> usize {
    const OFTEN: &[u8] = b"zqjxkvwybgfpmhduclrsnoiate";
    match OFTEN.iter().position(|&one| one == byte) {
        Some(at) => 10 + at,
        None if byte == b' ' || byte == b'\t' => 40,
        None if byte.is_ascii_digit() || b"_.,()=;:\"-/".contains(&byte) => 20,
        None => 0,
    }
}

impl Needle {
    fn new(text: &str, fold: bool) -> Self {
        if fold {
            Self::Folded(Folded::new(text))
        } else {
            Self::Exact(Box::new(memmem::Finder::new(text).into_owned()))
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Exact(finder) => finder.needle().len(),
            Self::Folded(folded) => folded.text.len(),
        }
    }

    fn find(&self, hay: &[u8], from: usize) -> Option<usize> {
        match self {
            Self::Exact(finder) => Some(from + finder.find(hay.get(from..)?)?),
            Self::Folded(folded) => folded.find(hay, from),
        }
    }
}

#[derive(Debug)]
enum How {
    /// Any of these.
    Literal { needles: Vec<Needle>, word: bool },
    Expression {
        regex: Regex,
        /// One of these is in every match, when that is known.
        needs: Option<Vec<Needle>>,
        /// No match goes past the end of a line.
        in_line: bool,
    },
}

/// Finds a query's text.
#[derive(Debug)]
pub struct Matcher(How);

impl Matcher {
    /// A matcher for `text`. The error says what is wrong with a regular expression; it is empty
    /// when there is nothing to look for.
    pub fn new(text: &str, case: bool, word: bool, regex: bool) -> Result<Self, String> {
        if text.is_empty() {
            return Err(String::new());
        }
        if regex {
            // The engine folds ASCII letters only, and so does the search for what is needed.
            let needs =
                literals::required(text).filter(|all| case || all.iter().all(|one| one.is_ascii()));
            return expression(text, case, word, needs, literals::within_a_line(text));
        }
        if case || text.is_ascii() {
            return Ok(Self(How::Literal {
                needles: vec![Needle::new(text, !case)],
                word,
            }));
        }
        let needs = text
            .split(|c: char| !c.is_ascii())
            .max_by_key(|run| run.len())
            .filter(|run| !run.is_empty())
            .map(|run| vec![run.to_owned()]);
        expression(&every_case(text), false, word, needs, !text.contains('\n'))
    }

    /// TODO, FIXME, HACK and XXX as whole words, in capitals.
    pub fn todo() -> Self {
        Self(How::Literal {
            needles: TODO_TAGS
                .iter()
                .map(|tag| Needle::new(tag, false))
                .collect(),
            word: true,
        })
    }

    /// Whether `bytes` may hold a match. False is certain, and found out quickly.
    pub fn may_match(&self, bytes: &[u8]) -> bool {
        let needles = match &self.0 {
            How::Literal { needles, .. }
            | How::Expression {
                needs: Some(needles),
                ..
            } => needles,
            How::Expression { needs: None, .. } => return true,
        };
        needles.iter().any(|needle| needle.find(bytes, 0).is_some())
    }

    /// The first match in `bytes`, with what of them reads as text.
    pub(crate) fn first<'a>(&self, bytes: &'a [u8]) -> Option<(Cow<'a, str>, Span)> {
        if !self.may_match(bytes) {
            return None;
        }
        let text = String::from_utf8_lossy(bytes);
        let mut found = Vec::new();
        self.find(&text, &mut found);
        Some((text, *found.first()?))
    }

    /// Puts the matches in `text` into `out`, in order and apart from each other.
    pub fn find(&self, text: &str, out: &mut Vec<Span>) {
        out.clear();
        match &self.0 {
            How::Literal { needles, word } => {
                for needle in needles {
                    literal(text.as_bytes(), needle, *word, out);
                }
                if needles.len() > 1 {
                    out.sort_unstable();
                    let mut end = 0;
                    out.retain(|&(from, to)| {
                        let apart = from >= end;
                        end = if apart { to } else { end };
                        apart
                    });
                }
            }
            How::Expression {
                regex,
                needs: Some(needs),
                in_line: true,
            } => {
                in_lines(text, regex, needs, out);
            }
            How::Expression { regex, .. } => {
                if self.may_match(text.as_bytes()) {
                    run(regex, text, 0, out);
                }
            }
        }
    }
}

fn expression(
    pattern: &str,
    case: bool,
    word: bool,
    needs: Option<Vec<String>>,
    in_line: bool,
) -> Result<Matcher, String> {
    let flags = if case { "(?m)" } else { "(?mi)" };
    let full = if word {
        format!(r"{flags}\b(?:{pattern})\b")
    } else {
        format!("{flags}{pattern}")
    };
    let regex = Regex::new(&full).map_err(|error| {
        let error = error.to_string();
        let last = error.lines().last().unwrap_or("Not a valid expression");
        last.trim().to_owned()
    })?;
    let needs = needs.map(|all| all.iter().map(|one| Needle::new(one, !case)).collect());
    Ok(Matcher(How::Expression {
        regex,
        needs,
        in_line,
    }))
}

/// An expression for `text` in any case: the engine folds ASCII letters only, so every other one
/// becomes the class of its cases, "é" being "[éÉ]".
fn every_case(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let one = |mut cases: Box<dyn Iterator<Item = char>>| match (cases.next(), cases.next()) {
            (Some(one), None) => one,
            // "ß" in capitals is two letters, which a class can't say.
            _ => c,
        };
        let mut forms = vec![
            c,
            one(Box::new(c.to_lowercase())),
            one(Box::new(c.to_uppercase())),
        ];
        forms.sort_unstable();
        forms.dedup();
        let escaped = |c: &char| regex_lite::escape(c.encode_utf8(&mut [0; 4]));
        if forms.len() > 1 {
            out.push('[');
            out.extend(forms.iter().map(escaped));
            out.push(']');
        } else {
            out.push_str(&escaped(&c));
        }
    }
    out
}

pub(super) fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

/// Whether the bytes from `from` to `to` stand as a word of their own.
pub(super) fn is_apart(text: &[u8], from: usize, to: usize) -> bool {
    let before = from.checked_sub(1).and_then(|at| text.get(at));
    !before.is_some_and(|&byte| is_word(byte)) && !text.get(to).is_some_and(|&byte| is_word(byte))
}

fn literal(text: &[u8], needle: &Needle, word: bool, out: &mut Vec<Span>) {
    let mut from = 0;
    while let Some(at) = needle.find(text, from) {
        let end = at + needle.len();
        if !word || is_apart(text, at, end) {
            out.push((at, end));
        }
        from = end.max(at + 1);
    }
}

fn run(regex: &Regex, text: &str, base: usize, out: &mut Vec<Span>) {
    let found = regex.find_iter(text).filter(|found| !found.is_empty());
    out.extend(found.map(|found| (base + found.start(), base + found.end())));
}

/// Runs the expression on the lines that hold what it needs, and on no others.
fn in_lines(text: &str, regex: &Regex, needs: &[Needle], out: &mut Vec<Span>) {
    let bytes = text.as_bytes();
    // The next place of each needle at or after `from`.
    let mut next: Vec<_> = needs.iter().map(|needle| needle.find(bytes, 0)).collect();
    while let Some(at) = next.iter().flatten().min().copied() {
        let (start, end) = line_around(bytes, at);
        if let Some(line) = text.get(start..end) {
            run(regex, line, start, out);
        }
        for (next, needle) in next.iter_mut().zip(needs) {
            if next.is_some_and(|at| at < end) {
                *next = needle.find(bytes, end);
            }
        }
    }
}

/// The line `at` is in, without its line feed.
pub(super) fn line_around(text: &[u8], at: usize) -> Span {
    let (before, after) = text.split_at(at.min(text.len()));
    let start = memchr::memrchr(b'\n', before).map_or(0, |at| at + 1);
    let end = memchr::memchr(b'\n', after).map_or(text.len(), |end| before.len() + end);
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found<'a>(text: &'a str, matcher: &Matcher) -> Vec<&'a str> {
        let mut out = Vec::new();
        matcher.find(text, &mut out);
        out.iter().map(|&(from, to)| &text[from..to]).collect()
    }

    #[test]
    fn letters_in_either_case_at_any_place() {
        let matcher = Matcher::new("Jaz_z", false, false, false).unwrap();
        for text in ["jaz_z", "xxJAZ_ZxjAz_Z", "jjaz_zz", "zjaz_"] {
            let lower = text.to_ascii_lowercase();
            assert_eq!(
                found(text, &matcher).len(),
                lower.matches("jaz_z").count(),
                "{text}"
            );
        }
        assert_eq!(
            found("aAaaA", &Matcher::new("aa", false, false, false).unwrap()),
            ["aA", "aa"]
        );
    }

    #[test]
    fn letters_outside_ascii_fold_too() {
        let any = |text: &str| Matcher::new(text, false, false, false).unwrap();
        assert_eq!(found("Ärger und ärger", &any("ärger")), ["Ärger", "ärger"]);
        assert_eq!(found("É é e", &any("é")), ["É", "é"]);
        assert_eq!(found("Straße (x)", &any("ße (X")), ["ße (x"]);
        assert_eq!(found("arger", &any("ärger")), [""; 0]);
    }

    #[test]
    fn the_quick_ways_change_nothing_that_is_found() {
        let text = "Colour and color\r\nset_value getValue setValue\n\n2026-10-16\nabc abc\nend";
        for pattern in [
            "colou?r",
            r"(get|set)Value",
            r"\d{4}-\d{2}",
            "Colour|setV",
            "^abc",
            "abc$",
            r"\w+value\b",
            r"\x43olour",
            r"\u0063olor",
            r"\U00000065nd",
            r"\x{61}bc abc",
            r"color\s+set",
            "end$",
            "and.*$",
            "value|abc",
        ] {
            let matcher = Matcher::new(pattern, false, false, true).unwrap();
            let regex = Regex::new(&format!("(?mi){pattern}")).unwrap();
            let plain: Vec<&str> = regex.find_iter(text).map(|found| found.as_str()).collect();
            assert!(!plain.is_empty(), "{pattern}");
            assert_eq!(found(text, &matcher), plain, "{pattern}");
        }
    }

    #[test]
    fn what_is_wrong_with_an_expression_is_said_in_a_line() {
        let error = Matcher::new("needle(", false, false, true).unwrap_err();
        assert!(!error.is_empty() && !error.contains('\n'), "{error:?}");
        assert_eq!(Matcher::new("", false, false, false).unwrap_err(), "");
    }
}
