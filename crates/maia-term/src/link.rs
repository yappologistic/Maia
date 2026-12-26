//! What a word in the terminal points at: a web address, or a path as `ls`, `grep -n` and
//! compilers print it (`src/main.rs:12:5`). Only the line under the pointer is looked at, and a
//! path only counts once it was found on disk.

use std::ops::Range;
use std::path::{Component, Path, PathBuf};

use maia_base::paths::leads_away;
use maia_base::uri;

/// What a word points at, as it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A web address.
    Address(String),
    /// A path. A relative one starts from the shell's folder.
    Path {
        /// The path as written.
        path: PathBuf,
        /// The line it was followed by.
        line: Option<u32>,
        /// The column after that.
        column: Option<u32>,
    },
}

/// The schemes an address is known by.
const SCHEMES: [&str; 3] = ["https://", "http://", "file://"];

/// Characters that end a path or address written in running text.
fn ends_word(character: char) -> bool {
    character.is_whitespace() || matches!(character, '"' | '\'' | '`' | '<' | '>' | '|' | '\0')
}

/// The link in `line` at byte `at`: the bytes it takes, and what it points at.
pub fn link_at(line: &str, at: usize) -> Option<(Range<usize>, Target)> {
    let (before, after) = line.split_at_checked(at)?;
    if after.chars().next().is_none_or(ends_word) {
        return None;
    }
    let from = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| !ends_word(*c))
        .last()
        .map_or(at, |(from, _)| from);
    let to = after
        .find(ends_word)
        .map_or(line.len(), |length| at + length);
    let word = line.get(from..to)?;
    let schemes = SCHEMES.iter().flat_map(|scheme| word.match_indices(scheme));
    if let Some((nearest, ())) = schemes
        .clone()
        .map(|(start, _)| (from + start, ()))
        .filter(|(start, ())| *start <= at)
        .max()
    {
        return address_at(line, nearest..to).filter(|(range, _)| range.contains(&at));
    }
    if schemes.clone().next().is_some() {
        return None;
    }
    // Brackets are not part of a path, nor is what stands before the last `=` of an option.
    let from = from
        + (word.len()
            - word
                .trim_start_matches(['(', '[', '{', ',', ';', '='])
                .len());
    let from = line
        .get(from..to)?
        .rfind('=')
        .map_or(from, |equals| from + equals + 1);
    let to = from + numbered(line.get(from..trim_end(line, from..to))?);
    let (path, row, column) = split_line(line.get(from..to)?);
    if path.is_empty() || path.chars().all(|c| matches!(c, '.' | ':')) || !(from..to).contains(&at)
    {
        return None;
    }
    Some((
        from..to,
        Target::Path {
            path: path.into(),
            line: row,
            column,
        },
    ))
}

/// The address that starts at the start of `range`.
fn address_at(line: &str, range: Range<usize>) -> Option<(Range<usize>, Target)> {
    let range = range.start..trim_end(line, range);
    let address = line.get(range.clone())?;
    if SCHEMES.contains(&address) || !SCHEMES.iter().any(|scheme| address.starts_with(scheme)) {
        return None;
    }
    let target = if address.starts_with("file://") {
        Target::Path {
            path: file_address(address.as_bytes())?,
            line: None,
            column: None,
        }
    } else {
        Target::Address(address.to_owned())
    };
    Some((range, target))
}

/// What the address of a hyperlink points at; `None` for one without a scheme, which nothing
/// could open, or which would be taken for something else.
pub(crate) fn target_of(address: &str) -> Option<Target> {
    if let Some(path) = file_address(address.as_bytes()) {
        return Some(Target::Path {
            path,
            line: None,
            column: None,
        });
    }
    let (scheme, rest) = address.split_once(':')?;
    let is_scheme = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    (is_scheme && !rest.is_empty()).then(|| Target::Address(address.to_owned()))
}

/// The path in a `file://host/path` address, as shells and `ls --hyperlink` write them.
pub(crate) fn file_address(address: &[u8]) -> Option<PathBuf> {
    let rest = address.strip_prefix(b"file://")?;
    uri::path_after_host(rest.get(memchr::memchr(b'/', rest)?..)?)
}

/// The end of a link, less what ends the sentence around it: a full stop, comma or colon after
/// it, and a closing bracket it did not open.
fn trim_end(line: &str, range: Range<usize>) -> usize {
    let Some(word) = line.get(range.clone()) else {
        return range.end;
    };
    let count = |bracket: char| word.matches(bracket).count();
    // How many more of each bracket close than open.
    let mut extra = [('(', ')'), ('[', ']'), ('{', '}')]
        .map(|(open, close)| (close, count(close).saturating_sub(count(open))));
    let mut end = range.end;
    for character in word.chars().rev() {
        let bracket = extra.iter_mut().find(|(close, _)| *close == character);
        match (character, bracket) {
            ('.' | ',' | ';' | ':' | '!' | '?', _) => {}
            (_, Some((_, extra))) if *extra > 0 => *extra -= 1,
            _ => break,
        }
        end -= character.len_utf8();
    }
    end
}

/// How long a path is with the line and column after it, when text runs on after another colon,
/// as `grep -n` writes `notes.txt:7:the match`.
fn numbered(word: &str) -> usize {
    let bytes = word.as_bytes();
    // The end of the digits after a colon at `colon`, when nothing but another colon follows.
    let number = |colon: usize| {
        let digits = bytes
            .get(colon + 1..)?
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        let end = colon + 1 + digits;
        (bytes.get(colon) == Some(&b':')
            && digits > 0
            && bytes.get(end).is_none_or(|&byte| byte == b':'))
        .then_some(end)
    };
    for colon in memchr::memchr_iter(b':', bytes).filter(|&colon| colon > 0) {
        if let Some(end) = number(colon) {
            return number(end).unwrap_or(end);
        }
    }
    word.len()
}

/// `path:line:column`, `path:line` or `path`, as compilers and `grep -n` write it.
pub fn split_line(word: &str) -> (&str, Option<u32>, Option<u32>) {
    let number = |text: &str| {
        text.bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| text.parse().ok())
            .flatten()
    };
    let split = |text| -> Option<(&str, u32)> {
        let (before, after) = str::rsplit_once(text, ':')?;
        let number = number(after)?;
        (!before.is_empty()).then_some((before, number))
    };
    match split(word) {
        Some((before, last)) => match split(before) {
            Some((path, line)) => (path, Some(line), Some(last)),
            None => (before, Some(last), None),
        },
        None => (word, None, None),
    }
}

/// The path a link names, with `~` for `home` and a relative one from `base`, without `.` and
/// `..`, and whether it is a folder; `None` when nothing is there, or when it is on another
/// computer than `home` and `own`, the folder that the person went to. Reads the disk: for a
/// worker.
pub fn resolve(
    path: &Path,
    base: Option<&Path>,
    home: &Path,
    own: &Path,
) -> Option<(PathBuf, bool)> {
    let path = match path.strip_prefix("~") {
        Ok(rest) => home.join(rest),
        Err(_) if path.is_absolute() => path.to_owned(),
        Err(_) => base?.join(path),
    };
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => _ = plain.pop(),
            part => plain.push(part),
        }
    }
    if leads_away(own, &plain) && leads_away(home, &plain) {
        return None;
    }
    let about = std::fs::metadata(&plain).ok()?;
    Some((plain, about.is_dir()))
}
