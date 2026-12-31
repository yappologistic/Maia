//! As much XML as books need: tags, their attributes and the text between.

use std::borrow::Cow;

/// A piece of a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Piece<'a> {
    /// A tag, by its name without the prefix of a namespace. Books write names in small
    /// letters, as XHTML has them.
    Tag(Tag<'a>),
    /// Text, its entities still as they are written.
    Text(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Tag<'a> {
    pub(super) name: &'a str,
    /// The same with its prefix.
    pub(super) written: &'a str,
    attributes: &'a str,
    /// `</p>`
    pub(super) closes: bool,
    /// `<br/>`
    pub(super) empty: bool,
}

/// The pieces of `text` in order. What is damaged ends it.
pub(super) fn pieces(text: &str) -> impl Iterator<Item = Piece<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        loop {
            if rest.is_empty() {
                return None;
            }
            let Some(inner) = rest.strip_prefix('<') else {
                let (before, after) = rest.split_at(rest.find('<').unwrap_or(rest.len()));
                rest = after;
                return Some(Piece::Text(before));
            };
            if let Some(data) = inner.strip_prefix("![CDATA[") {
                let (data, after) = data.split_once("]]>").unwrap_or((data, ""));
                rest = after;
                return Some(Piece::Text(data));
            }
            // Notes, declarations and instructions say nothing.
            let ends = [("!--", "-->"), ("!", ">"), ("?", "?>")];
            let silent = ends.iter().find(|(begins, _)| inner.starts_with(begins));
            if let Some((begins, ends)) = silent {
                let inner = inner.strip_prefix(begins).unwrap_or(inner);
                rest = inner.split_once(ends).map_or("", |(_, after)| after);
                continue;
            }
            let Some(end) = end_of_tag(inner) else {
                rest = "";
                return None;
            };
            let (inside, after) = inner.split_at(end);
            rest = after.strip_prefix('>').unwrap_or(after);
            return Some(Piece::Tag(tag(inside)));
        }
    })
}

/// Where the tag ends: at the first `>` outside of quotes. One quote too many must not take the
/// rest of the book along, so then it is the first of all.
fn end_of_tag(inner: &str) -> Option<usize> {
    let mut quote = None;
    for (at, letter) in inner.char_indices() {
        match (quote, letter) {
            (None, '>') => return Some(at),
            (None, '"' | '\'') => quote = Some(letter),
            (None, '<') => break,
            (Some(open), _) if open == letter => quote = None,
            // Attributes are short. This is a quote that nobody closed.
            _ if at > 64 << 10 => break,
            _ => {}
        }
    }
    inner.find('>')
}

fn tag(inside: &str) -> Tag<'_> {
    let (closes, inside) = match inside.strip_prefix('/') {
        Some(inside) => (true, inside),
        None => (false, inside),
    };
    let (empty, inside) = match inside.strip_suffix('/') {
        Some(inside) => (true, inside),
        None => (false, inside),
    };
    let end = inside.find(char::is_whitespace).unwrap_or(inside.len());
    let (name, attributes) = inside.split_at(end);
    Tag {
        name: without_prefix(name),
        written: name,
        attributes,
        closes,
        empty,
    }
}

fn without_prefix(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, name)| name)
}

impl Tag<'_> {
    /// Which other part it speaks of, in an office document: its `r:id`, beside which there may be
    /// an `id` of its own.
    pub(super) fn relation(&self) -> Option<String> {
        let attributes = self.attributes.split_once(":id").map(|(_, after)| after)?;
        let rest = attributes.trim_start().strip_prefix('=')?.trim_start();
        let quote = rest.chars().next().filter(|it| matches!(it, '"' | '\''))?;
        let (value, _) = rest.strip_prefix(quote)?.split_once(quote)?;
        Some(plain(value).into_owned())
    }

    /// The value of an attribute, its entities read, whatever namespace it is of.
    pub(super) fn attribute(&self, wanted: &str) -> Option<String> {
        let mut rest = self.attributes;
        while let Some((name, after)) = rest.split_once('=') {
            let after = after.trim_start();
            let quote = after
                .chars()
                .next()
                .filter(|first| matches!(first, '"' | '\''));
            let (value, after) = match quote {
                Some(quote) => {
                    let inside = after.strip_prefix(quote).unwrap_or(after);
                    inside.split_once(quote).unwrap_or((inside, ""))
                }
                None => after.split_once(char::is_whitespace).unwrap_or((after, "")),
            };
            // Before the name there may be an attribute without a value.
            let name = name.split_whitespace().next_back().unwrap_or_default();
            if without_prefix(name).eq_ignore_ascii_case(wanted) {
                return Some(plain(value).into_owned());
            }
            rest = after;
        }
        None
    }
}

/// `text` with its entities read. What is no entity stays as it is.
pub(super) fn plain(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        // The longest name known has eight letters.
        let end = after.bytes().take(12).position(|byte| byte == b';');
        let found = end
            .and_then(|end| after.split_at_checked(end))
            .and_then(|(name, after)| Some((entity(name)?, after.strip_prefix(';')?)));
        if let Some((letter, after)) = found {
            out.push(letter);
            rest = after;
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// The entities that typesetters use, with those of XML itself.
const ENTITIES: [(&str, char); 48] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("nbsp", '\u{a0}'),
    ("shy", '\u{ad}'),
    ("ensp", ' '),
    ("emsp", ' '),
    ("thinsp", ' '),
    ("ndash", '–'),
    ("mdash", '—'),
    ("hellip", '…'),
    ("lsquo", '‘'),
    ("rsquo", '’'),
    ("sbquo", '‚'),
    ("ldquo", '“'),
    ("rdquo", '”'),
    ("bdquo", '„'),
    ("laquo", '«'),
    ("raquo", '»'),
    ("lsaquo", '‹'),
    ("rsaquo", '›'),
    ("bull", '•'),
    ("middot", '·'),
    ("copy", '©'),
    ("reg", '®'),
    ("trade", '™'),
    ("sect", '§'),
    ("para", '¶'),
    ("dagger", '†'),
    ("deg", '°'),
    ("times", '×'),
    ("euro", '€'),
    ("pound", '£'),
    ("frac12", '½'),
    ("auml", 'ä'),
    ("ouml", 'ö'),
    ("uuml", 'ü'),
    ("Auml", 'Ä'),
    ("Ouml", 'Ö'),
    ("Uuml", 'Ü'),
    ("szlig", 'ß'),
    ("eacute", 'é'),
    ("egrave", 'è'),
    ("agrave", 'à'),
    ("ccedil", 'ç'),
    ("ntilde", 'ñ'),
];

/// The letter an entity stands for, by its number or its name.
fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code).filter(|letter| *letter != '\0');
    }
    ENTITIES
        .iter()
        .find_map(|(known, letter)| (*known == name).then_some(*letter))
}
