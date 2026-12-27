//! TOML 1.0: tables and arrays of tables, dotted and quoted keys, inline tables, arrays, every
//! kind of string, numbers in all their notations, dates and times.

use std::borrow::Cow;

use super::build::{Builder, ROOT};
use super::scan::Scan;
use super::{Kind, Tree, Wrong};

/// Arrays and inline tables inside each other, and parts of a dotted key. Nobody writes more by
/// hand, and reading a value uses the thread's stack for each level.
const MOST_DEPTH: usize = 128;

/// The tree of a TOML text.
pub(super) fn toml(text: &str) -> Result<Tree, Wrong> {
    let mut reader = Reader {
        scan: Scan::new(text),
        builder: Builder::new(Kind::Map),
    };
    // Where lines with keys go.
    let mut table = ROOT;
    loop {
        reader.blank();
        if reader.scan.next().is_none() || reader.builder.is_full() {
            return Ok(reader.builder.finish(ROOT));
        }
        if reader.scan.take(b"[[") {
            let (parent, name) = reader.key(ROOT)?;
            reader.expect(b"]]", "Expected ']]'")?;
            let (list, _) = reader.builder.find_or_add(parent, &name, Kind::List);
            if reader.builder.kind(list) != Some(Kind::List) {
                return Err(reader.scan.wrong("Key is not an array of tables"));
            }
            table = reader.builder.add(list, None, Kind::Map, 0..0);
        } else if reader.scan.take(b"[") {
            let (parent, name) = reader.key(ROOT)?;
            reader.expect(b"]", "Expected ']'")?;
            table = reader.table(parent, &name)?;
        } else {
            reader.pair(table, 0)?;
        }
        reader.end_of_line()?;
    }
}

struct Reader<'a> {
    scan: Scan<'a>,
    builder: Builder,
}

impl<'a> Reader<'a> {
    /// `key = value`, into `map`.
    fn pair(&mut self, map: u32, depth: usize) -> Result<(), Wrong> {
        let (map, name) = self.key(map)?;
        self.expect(b"=", "Expected '='")?;
        self.spaces();
        let (item, was_there) = self.builder.find_or_add(map, &name, Kind::Null);
        if was_there {
            let name = super::start_of(&name);
            return Err(self.scan.wrong(format!("'{name}' is defined twice")));
        }
        self.value(item, depth)
    }

    /// Reads a key, perhaps a dotted one. Gives its last part and the table that goes in.
    fn key(&mut self, map: u32) -> Result<(u32, Cow<'a, str>), Wrong> {
        let mut map = map;
        for _ in 0..MOST_DEPTH {
            self.spaces();
            let part = match self.scan.next() {
                Some(b'"') => {
                    self.scan.at += 1;
                    let mut part = String::new();
                    self.basic(&mut part, false)?;
                    Cow::Owned(part)
                }
                Some(b'\'') => {
                    self.scan.at += 1;
                    Cow::Borrowed(self.literal(false)?)
                }
                _ => {
                    let is_bare = |byte: u8| byte.is_ascii_alphanumeric() || b"_-".contains(&byte);
                    Cow::Borrowed(self.scan.take_while(is_bare))
                }
            };
            // Only one in quotes may be empty.
            if part.is_empty()
                && self
                    .scan
                    .text
                    .as_bytes()
                    .get(self.scan.at.wrapping_sub(1))
                    .is_none_or(|b| !b"\"'".contains(b))
            {
                return Err(self.scan.wrong("Expected a key"));
            }
            self.spaces();
            if !self.scan.take(b".") {
                return Ok((map, part));
            }
            map = self.table(map, &part)?;
        }
        Err(self.scan.wrong("Nested too deeply"))
    }

    /// The table under `key` of `map`, made when it is missing. Of an array of tables, the last.
    fn table(&mut self, map: u32, key: &str) -> Result<u32, Wrong> {
        let (item, _) = self.builder.find_or_add(map, key, Kind::Map);
        let table = match self.builder.kind(item) {
            Some(Kind::List) => self.builder.last_of(item),
            _ => Some(item),
        };
        table
            .filter(|&table| self.builder.kind(table) == Some(Kind::Map))
            .ok_or_else(|| self.scan.wrong("Key is not a table"))
    }

    /// Reads a value into `item`.
    fn value(&mut self, item: u32, depth: usize) -> Result<(), Wrong> {
        if depth > MOST_DEPTH {
            return Err(self.scan.wrong("Nested too deeply"));
        }
        let begin = self.builder.text.len();
        if self.scan.take(b"[") {
            self.builder.set(item, Kind::List, 0..0);
            return self.list(item, depth);
        }
        if self.scan.take(b"{") {
            self.builder.set(item, Kind::Map, 0..0);
            return self.inline_table(item, depth);
        }
        let kind = if self.scan.take(b"\"") {
            let is_long = self.scan.take(b"\"\"");
            let mut text = std::mem::take(&mut self.builder.text);
            let read = self.basic(&mut text, is_long);
            self.builder.text = text;
            read?;
            Kind::Text
        } else if self.scan.take(b"'") {
            let is_long = self.scan.take(b"''");
            let text = self.literal(is_long)?;
            self.builder.text.push_str(text);
            Kind::Text
        } else {
            let word = self.word();
            self.builder.text.push_str(word);
            match word {
                "true" | "false" => Kind::Boolean,
                "" => return Err(self.scan.wrong("Expected a value")),
                _ if is_date(word) => Kind::Date,
                _ if is_number(word) => Kind::Number,
                _ => {
                    let word = super::start_of(word);
                    return Err(self.scan.wrong(format!("'{word}' is not a value")));
                }
            }
        };
        let value = self.builder.since(begin);
        self.builder.set(item, kind, value);
        Ok(())
    }

    fn list(&mut self, list: u32, depth: usize) -> Result<(), Wrong> {
        loop {
            self.blank();
            if self.scan.take(b"]") || self.builder.is_full() {
                return Ok(());
            }
            let item = self.builder.add(list, None, Kind::Null, 0..0);
            self.value(item, depth + 1)?;
            self.blank();
            if !self.scan.take(b",") && self.scan.next() != Some(b']') {
                return Err(self.scan.wrong("Expected ',' or ']'"));
            }
        }
    }

    fn inline_table(&mut self, map: u32, depth: usize) -> Result<(), Wrong> {
        loop {
            self.blank();
            if self.scan.take(b"}") || self.builder.is_full() {
                return Ok(());
            }
            self.pair(map, depth + 1)?;
            self.blank();
            if !self.scan.take(b",") && self.scan.next() != Some(b'}') {
                return Err(self.scan.wrong("Expected ',' or '}'"));
            }
        }
    }

    /// Everything up to what ends a number, a date or a word. A date may be followed by one
    /// space and the time.
    fn word(&mut self) -> &'a str {
        let begin = self.scan.at;
        let is_part = |byte: u8| !b", ]}#\n\r\t".contains(&byte);
        let word = self.scan.take_while(is_part);
        let is_day = word.len() == 10 && is_date(word);
        if is_day && matches!(self.scan.rest(), [b' ', b'0'..=b'9', ..]) {
            self.scan.at += 1;
            self.scan.take_while(is_part);
        }
        self.scan.text.get(begin..self.scan.at).unwrap_or_default()
    }

    /// Adds the rest of a text in double quotes to `text`, its escapes undone. The opening quotes
    /// were read; `is_long` when there were three.
    fn basic(&mut self, text: &mut String, is_long: bool) -> Result<(), Wrong> {
        if is_long {
            self.line_break();
        }
        loop {
            let rest = self.scan.rest();
            let special = if is_long {
                memchr::memchr2(b'"', b'\\', rest)
            } else {
                memchr::memchr3(b'"', b'\\', b'\n', rest)
            };
            let special = special.unwrap_or(rest.len());
            text.push_str(self.scan.take_bytes(special));
            match self.scan.next() {
                Some(b'"') if !is_long => {
                    self.scan.at += 1;
                    return Ok(());
                }
                Some(b'"') => {
                    // Two more may stand right before the three that close it.
                    let quotes = self.scan.take_while(|byte| byte == b'"').len();
                    if quotes < 3 {
                        text.push_str(if quotes == 1 { "\"" } else { "\"\"" });
                        continue;
                    }
                    let inside = (quotes - 3).min(2);
                    self.scan.at -= quotes - 3 - inside;
                    text.extend(std::iter::repeat_n('"', inside));
                    return Ok(());
                }
                Some(b'\\') => {
                    self.scan.at += 1;
                    self.escape(text, is_long)?;
                }
                _ => return Err(self.scan.wrong("Text without an end")),
            }
        }
    }

    /// Adds what is written after a backslash.
    fn escape(&mut self, text: &mut String, is_long: bool) -> Result<(), Wrong> {
        let wrong = |scan: &Scan<'_>| scan.wrong("Not a character");
        let code = self.scan.next();
        // At the end of a line it joins the line to the next.
        if is_long && code.is_some_and(|byte| b" \t\r\n".contains(&byte)) {
            self.scan.take_while(|byte| b" \t\r\n".contains(&byte));
            return Ok(());
        }
        self.scan.at += 1;
        text.push(match code {
            Some(b'n') => '\n',
            Some(b't') => '\t',
            Some(b'r') => '\r',
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(b'e') => '\u{1b}',
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(size @ (b'x' | b'u' | b'U')) => {
                let digits = match size {
                    b'x' => 2,
                    b'u' => 4,
                    _ => 8,
                };
                let code = self.scan.hexadecimal(digits);
                let code = code.ok_or_else(|| wrong(&self.scan))?;
                char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
            }
            _ => {
                self.scan.at -= 1;
                return Err(wrong(&self.scan));
            }
        });
        Ok(())
    }

    /// The rest of a text in single quotes, which is taken as it is written.
    fn literal(&mut self, is_long: bool) -> Result<&'a str, Wrong> {
        if !is_long {
            let text = self.scan.take_while(|byte| byte != b'\'' && byte != b'\n');
            return if self.scan.take(b"'") {
                Ok(text)
            } else {
                Err(self.scan.wrong("Text without an end"))
            };
        }
        self.line_break();
        let begin = self.scan.at;
        let Some(end) = memchr::memmem::find(self.scan.rest(), b"'''") else {
            return Err(self.scan.wrong("Text without an end"));
        };
        self.scan.at += end + 3;
        for _ in 0..2 {
            self.scan.take(b"'");
        }
        let text = self.scan.text.get(begin..self.scan.at - 3);
        Ok(text.unwrap_or_default())
    }

    fn line_break(&mut self) {
        let _ = self.scan.take(b"\r\n") || self.scan.take(b"\n");
    }

    fn expect(&mut self, expected: &[u8], otherwise: &str) -> Result<(), Wrong> {
        self.spaces();
        if self.scan.take(expected) {
            Ok(())
        } else {
            Err(self.scan.wrong(otherwise))
        }
    }

    fn spaces(&mut self) {
        self.scan.take_while(|byte| byte == b' ' || byte == b'\t');
    }

    /// Goes past spaces, line breaks and comments.
    fn blank(&mut self) {
        loop {
            self.scan.take_while(|byte| b" \t\r\n".contains(&byte));
            if self.scan.next() != Some(b'#') {
                return;
            }
            self.scan.skip_line();
        }
    }

    fn end_of_line(&mut self) -> Result<(), Wrong> {
        self.spaces();
        if self.builder.is_full() {
            return Ok(());
        }
        if self.scan.next() == Some(b'#') {
            self.scan.skip_line();
        }
        match self.scan.rest() {
            [] | [b'\n', ..] | [b'\r', b'\n', ..] => Ok(()),
            _ => Err(self.scan.wrong("Expected the end of the line")),
        }
    }
}

/// `1979-05-27`, `07:32:00` or both.
fn is_date(word: &str) -> bool {
    let bytes = word.as_bytes();
    bytes.len() >= 8
        && bytes.first().is_some_and(u8::is_ascii_digit)
        && (bytes.get(4) == Some(&b'-') || bytes.get(2) == Some(&b':'))
}

fn is_number(word: &str) -> bool {
    let word = word.strip_prefix(['+', '-']).unwrap_or(word);
    if matches!(word, "inf" | "nan") {
        return true;
    }
    if let Some(digits) = ["0x", "0o", "0b"]
        .iter()
        .find_map(|base| word.strip_prefix(base))
    {
        let is_digit = |byte: u8| byte.is_ascii_hexdigit() || byte == b'_';
        return !digits.is_empty() && digits.bytes().all(is_digit);
    }
    word.starts_with(|first: char| first.is_ascii_digit())
        && word
            .bytes()
            .all(|byte| byte.is_ascii_digit() || b"_.eE+-".contains(&byte))
}
