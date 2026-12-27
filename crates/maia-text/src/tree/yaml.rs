//! YAML 1.2. An alias shows what it names, plain words are typed as the core schema does it, and
//! several documents in one file are a list of them.

use std::collections::HashMap;
use std::ops::Range;

use saphyr_parser::{Event, Parser, ScalarStyle};

use super::build::{Builder, ROOT};
use super::{Kind, MOST_DEPTH, Tree, Wrong};

/// A map or list that is still being read.
struct Open {
    /// Where it is in the tree. `None` for one that is itself the key of a map: only that it is
    /// one is shown.
    item: Option<u32>,
    is_map: bool,
    /// The key whose value comes next.
    key: Option<Range<u32>>,
    /// Its name, 0 without one.
    anchor: usize,
}

/// The tree of a YAML text.
pub(super) fn yaml(text: &str) -> Result<Tree, Wrong> {
    let mut reader = Reader {
        builder: Builder::new(Kind::List),
        open: Vec::new(),
        anchors: HashMap::new(),
    };
    for event in Parser::new_from_str(text) {
        let (event, span) = event.map_err(|error| Wrong {
            what: error.info().to_owned(),
            line: error.marker().line(),
        })?;
        if reader.builder.is_full() {
            break;
        }
        if !reader.event(event) {
            return Err(Wrong {
                what: "Nested too deeply".to_owned(),
                line: span.start.line(),
            });
        }
    }
    let root = match reader.builder.only_child(ROOT) {
        Some(document) => document,
        None => ROOT,
    };
    Ok(reader.builder.finish(root))
}

struct Reader {
    builder: Builder,
    open: Vec<Open>,
    /// Values that have a name, by its number.
    anchors: HashMap<usize, u32>,
}

impl Reader {
    /// Takes in the next part of the text. `false` when it is nested too deeply.
    fn event(&mut self, event: Event<'_>) -> bool {
        match event {
            Event::Scalar(text, style, anchor, tag) => {
                let is_text = style != ScalarStyle::Plain
                    || tag.is_some_and(|tag| tag.is_yaml_core_schema() && tag.suffix == "str");
                let kind = if is_text { Kind::Text } else { kind_of(&text) };
                let text = if kind == Kind::Null { "null" } else { &text };
                let value = self.builder.keep(text);
                let item = self.place(kind, value);
                self.name(anchor, item);
            }
            Event::Alias(anchor) => self.alias(anchor),
            Event::SequenceStart(anchor, _) => self.begin(Kind::List, anchor),
            Event::MappingStart(anchor, _) => self.begin(Kind::Map, anchor),
            Event::SequenceEnd | Event::MappingEnd => {
                // Only now, so that nothing can name what it is in itself.
                if let Some(open) = self.open.pop() {
                    self.name(open.anchor, open.item);
                }
            }
            _ => {}
        }
        self.open.len() <= MOST_DEPTH
    }

    fn begin(&mut self, kind: Kind, anchor: usize) {
        let item = self.place(kind, 0..0);
        self.open.push(Open {
            item,
            is_map: kind == Kind::Map,
            key: None,
            anchor,
        });
    }

    fn name(&mut self, anchor: usize, item: Option<u32>) {
        if let Some(item) = item.filter(|_| anchor > 0) {
            self.anchors.insert(anchor, item);
        }
    }

    /// Where the next value goes, with the key it has there. `None` when it is a key itself, or
    /// part of one.
    fn holder(&mut self) -> Option<(u32, Option<Range<u32>>)> {
        let Some(open) = self.open.last_mut() else {
            return Some((ROOT, None));
        };
        let item = open.item?;
        if open.is_map {
            open.key.take().map(|key| (item, Some(key)))
        } else {
            Some((item, None))
        }
    }

    /// Puts a value where it belongs. Gives its place in the tree when it has one.
    fn place(&mut self, kind: Kind, value: Range<u32>) -> Option<u32> {
        let Some((holder, key)) = self.holder() else {
            self.set_key(kind, value);
            return None;
        };
        Some(self.builder.add(holder, key, kind, value))
    }

    /// YAML takes any value as a key. One that is not a single word shows as what it is.
    fn set_key(&mut self, kind: Kind, value: Range<u32>) {
        let key = match kind {
            Kind::Map => self.builder.keep("{…}"),
            Kind::List => self.builder.keep("[…]"),
            _ => value,
        };
        if let Some(open) = self.open.last_mut() {
            open.key = open.item.map(|_| key);
        }
    }

    fn alias(&mut self, anchor: usize) {
        let named = self.anchors.get(&anchor).copied();
        match (self.holder(), named) {
            (Some((holder, key)), Some(named)) => self.builder.copy(named, holder, key),
            (Some((holder, key)), None) => {
                let null = self.builder.keep("null");
                self.builder.add(holder, key, Kind::Null, null);
            }
            (None, _) => {
                let (kind, value) = named
                    .and_then(|named| self.builder.value(named))
                    .unwrap_or((Kind::Null, 0..0));
                self.set_key(kind, value);
            }
        }
    }
}

/// What a plain word is by the core schema.
fn kind_of(word: &str) -> Kind {
    match word {
        "" | "~" | "null" | "Null" | "NULL" => return Kind::Null,
        "true" | "True" | "TRUE" | "false" | "False" | "FALSE" => return Kind::Boolean,
        _ => {}
    }
    if is_number(word) {
        Kind::Number
    } else if is_date(word) {
        Kind::Date
    } else {
        Kind::Text
    }
}

fn is_number(word: &str) -> bool {
    let unsigned = word.strip_prefix(['-', '+']).unwrap_or(word);
    if matches!(unsigned, ".inf" | ".Inf" | ".INF") || matches!(word, ".nan" | ".NaN" | ".NAN") {
        return true;
    }
    let digits = |base, is_digit: fn(&u8) -> bool| {
        unsigned
            .strip_prefix(base)
            .is_some_and(|digits| !digits.is_empty() && digits.as_bytes().iter().all(is_digit))
    };
    let begins_as_one = unsigned.starts_with(|c: char| c.is_ascii_digit() || c == '.');
    digits("", u8::is_ascii_digit)
        || digits("0x", u8::is_ascii_hexdigit)
        || digits("0o", |digit| (b'0'..=b'7').contains(digit))
        || begins_as_one && unsigned.parse::<f64>().is_ok()
}

/// `2026-10-16`, perhaps with a time after it.
fn is_date(word: &str) -> bool {
    let Some((day, rest)) = word.as_bytes().split_at_checked(10) else {
        return false;
    };
    let is_day = day.iter().enumerate().all(|(at, byte)| match at {
        4 | 7 => *byte == b'-',
        _ => byte.is_ascii_digit(),
    });
    is_day && matches!(rest.first(), None | Some(b'T' | b't' | b' '))
}
