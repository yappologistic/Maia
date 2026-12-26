//! JSON and JSON Lines. Comments and trailing commas are accepted, since the settings files of
//! editors have both.

use std::ops::Range;

use super::build::{Builder, ROOT};
use super::scan::Scan;
use super::{Kind, MOST_DEPTH, Tree, Wrong};

/// Records read from JSON Lines. They are all alike, and a log can have millions.
const MOST_RECORDS: usize = 1000;

/// The tree of a JSON text.
pub(super) fn json(text: &str) -> Result<Tree, Wrong> {
    let mut scan = Scan::new(text);
    let mut builder = Builder::new(Kind::Null);
    if value(&mut scan, &mut builder, None)? {
        blank(&mut scan);
        if scan.next().is_some() {
            return Err(scan.wrong("Text after the value"));
        }
    }
    Ok(builder.finish(ROOT))
}

/// The tree of a text with one JSON value on each line. The first records are enough. A last
/// line that is still being written, or that was cut off, is left out.
pub(super) fn json_lines(text: &str) -> Result<Tree, Wrong> {
    let mut builder = Builder::new(Kind::List);
    let mut records = 0;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let mut scan = Scan::new(line);
        blank(&mut scan);
        if scan.next().is_none() {
            continue;
        }
        if records == MOST_RECORDS {
            builder.is_cut = true;
            break;
        }
        records += 1;
        let before = builder.mark(ROOT);
        let read = value(&mut scan, &mut builder, Some(ROOT)).and_then(|is_whole| {
            blank(&mut scan);
            if is_whole && scan.next().is_some() {
                return Err(scan.wrong("Text after the value"));
            }
            Ok(is_whole)
        });
        match read {
            Ok(true) => {}
            Ok(false) => break,
            Err(_) if !line.ends_with('\n') && records > 1 => {
                builder.take_back(ROOT, &before);
                break;
            }
            Err(wrong) => {
                let line = index + 1;
                return Err(Wrong { line, ..wrong });
            }
        }
    }
    Ok(builder.finish(ROOT))
}

/// Reads one value into `list`, or as the whole tree. `false` when there was no more room.
///
/// Containers are kept in a list of their own, not on the stack of the thread: text from
/// anywhere can nest as deep as it likes.
fn value(scan: &mut Scan<'_>, builder: &mut Builder, list: Option<u32>) -> Result<bool, Wrong> {
    let mut open: Vec<u32> = list.into_iter().collect();
    let outermost = open.len();
    let mut key = None;
    loop {
        blank(scan);
        if builder.is_full() {
            return Ok(false);
        }
        let (kind, text) = match scan.next() {
            Some(b'{') => (Kind::Map, 0..0),
            Some(b'[') => (Kind::List, 0..0),
            _ => scalar(scan, builder)?,
        };
        let item = if let Some(&parent) = open.last() {
            builder.add(parent, key.take(), kind, text)
        } else {
            builder.set(ROOT, kind, text);
            ROOT
        };
        if kind.holds() {
            scan.at += 1;
            open.push(item);
            if open.len() > MOST_DEPTH {
                return Err(scan.wrong("Nested too deeply"));
            }
        } else if open.len() > outermost {
            comma(scan, builder, open.last())?;
        }
        // Whatever is complete now is closed.
        while open.len() > outermost {
            blank(scan);
            let is_map = open.last().and_then(|&item| builder.kind(item)) == Some(Kind::Map);
            if !scan.take(if is_map { b"}" } else { b"]" }) {
                if is_map {
                    key = Some(name(scan, builder)?);
                }
                break;
            }
            open.pop();
            if open.len() > outermost {
                comma(scan, builder, open.last())?;
            }
        }
        if open.len() == outermost {
            return Ok(true);
        }
    }
}

/// Goes past the comma after a value. Before the end of what the value is in there may be none.
fn comma(scan: &mut Scan<'_>, builder: &Builder, container: Option<&u32>) -> Result<(), Wrong> {
    blank(scan);
    let is_map = container.and_then(|&item| builder.kind(item)) == Some(Kind::Map);
    let (end, expected) = if is_map {
        (b'}', "Expected ',' or '}'")
    } else {
        (b']', "Expected ',' or ']'")
    };
    if scan.take(b",") || scan.next() == Some(end) {
        Ok(())
    } else {
        Err(scan.wrong(expected))
    }
}

/// A key and the colon after it.
fn name(scan: &mut Scan<'_>, builder: &mut Builder) -> Result<Range<u32>, Wrong> {
    if scan.next() != Some(b'"') {
        return Err(scan.wrong("Expected a key"));
    }
    let name = string(scan, builder)?;
    blank(scan);
    if !scan.take(b":") {
        return Err(scan.wrong("Expected ':'"));
    }
    Ok(name)
}

fn scalar(scan: &mut Scan<'_>, builder: &mut Builder) -> Result<(Kind, Range<u32>), Wrong> {
    let word = match scan.next() {
        Some(b'"') => return Ok((Kind::Text, string(scan, builder)?)),
        None => return Err(scan.wrong("Unexpected end")),
        Some(_) => scan.take_while(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte)),
    };
    let kind = match word {
        "true" | "false" => Kind::Boolean,
        "null" => Kind::Null,
        _ if is_number(word) => Kind::Number,
        "" => return Err(scan.wrong("Unexpected character")),
        _ => return Err(scan.wrong(format!("'{}' is not a value", super::start_of(word)))),
    };
    Ok((kind, builder.keep(word)))
}

/// `-12.5e+3`: digits, perhaps with a sign, a fraction and an exponent.
fn is_number(word: &str) -> bool {
    let word = word.strip_prefix('-').unwrap_or(word);
    let (number, exponent) = word.split_once(['e', 'E']).unwrap_or((word, "0"));
    let (whole, fraction) = number.split_once('.').unwrap_or((number, "0"));
    let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
    let are_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    [whole, fraction, exponent].into_iter().all(are_digits)
}

/// Keeps a string in quotes with its escapes undone.
fn string(scan: &mut Scan<'_>, builder: &mut Builder) -> Result<Range<u32>, Wrong> {
    let begin = (scan.at, builder.text.len());
    scan.at += 1;
    loop {
        let rest = scan.rest();
        let Some(plain) = memchr::memchr2(b'"', b'\\', rest) else {
            // Said of the line it begins on: it runs to the end of the file.
            scan.at = begin.0;
            return Err(scan.wrong("Text without an end"));
        };
        builder.text.push_str(scan.take_bytes(plain));
        if scan.take(b"\"") {
            return Ok(builder.since(begin.1));
        }
        scan.at += 1;
        let character = escape(scan).ok_or_else(|| scan.wrong("Not a character"))?;
        builder.text.push(character);
    }
}

/// The character that is written after a backslash.
fn escape(scan: &mut Scan<'_>) -> Option<char> {
    let character = scan.text.get(scan.at..)?.chars().next()?;
    scan.at += character.len_utf8();
    Some(match character {
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        'b' => '\u{8}',
        'f' => '\u{c}',
        'u' => {
            let first = scan.hexadecimal(4)?;
            // Characters past the first 65,536 are written as two halves.
            let after = scan.at;
            let second = match first {
                0xd800..0xdc00 if scan.take(b"\\u") => scan.hexadecimal(4),
                _ => None,
            };
            if let Some(second @ 0xdc00..0xe000) = second {
                char::from_u32(0x1_0000 + ((first - 0xd800) << 10) + (second - 0xdc00))?
            } else {
                scan.at = after;
                char::from_u32(first).unwrap_or(char::REPLACEMENT_CHARACTER)
            }
        }
        other => other,
    })
}

/// Goes past spaces, line breaks and comments.
fn blank(scan: &mut Scan<'_>) {
    loop {
        scan.take_while(|byte| byte.is_ascii_whitespace());
        if scan.take(b"//") {
            scan.skip_line();
        } else if scan.take(b"/*") {
            let rest = scan.rest();
            let end = memchr::memmem::find(rest, b"*/");
            scan.at += end.map_or(rest.len(), |end| end + 2);
        } else {
            return;
        }
    }
}
