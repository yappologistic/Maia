//! As much TOML as manifests need: the keys of each table with their values as written.

use std::collections::HashMap;

/// A line `key = value`.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Entry {
    /// The table it is in; of a list of tables each has a number, `bin#0`, `bin#1`.
    pub(super) table: String,
    pub(super) key: String,
    /// The value with its quotes, one that spreads over several lines as a whole.
    pub(super) value: String,
}

/// Every table there is and every entry in them.
pub(super) fn entries(text: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut table = String::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if let Some((name, _)) = line.strip_prefix("[[").and_then(|l| l.split_once("]]")) {
            let count = counts.entry(name.trim().to_owned()).or_default();
            table = format!("{}#{count}", name.trim());
            *count += 1;
            continue;
        }
        if let Some((name, _)) = line.strip_prefix('[').and_then(|l| l.split_once(']')) {
            name.trim().clone_into(&mut table);
            continue;
        }
        let Some((key, value)) = key(line) else {
            continue;
        };
        let mut value = value.trim().to_owned();
        let quotes = ["\"\"\"", "'''"].into_iter().find(|q| value.starts_with(q));
        if let Some(quotes) = quotes {
            let mut found = value.matches(quotes).count();
            while found < 2
                && let Some(more) = lines.next()
            {
                found += more.matches(quotes).count();
                value.push('\n');
                value.push_str(more);
            }
        } else {
            let mut open = opened(&value);
            while open > 0
                && let Some(more) = lines.next()
            {
                open += opened(more);
                value.push(' ');
                value.push_str(more.trim());
            }
        }
        out.push(Entry {
            table: table.clone(),
            key,
            value,
        });
    }
    out
}

/// The key of a line without its quotes, and what follows the `=`.
fn key(line: &str) -> Option<(String, &str)> {
    for quote in ['"', '\''] {
        if let Some(rest) = line.strip_prefix(quote) {
            let (key, rest) = rest.split_once(quote)?;
            return Some((key.to_owned(), rest.trim_start().strip_prefix('=')?));
        }
    }
    let (key, value) = line.split_once('=')?;
    let key = key.trim();
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    (!key.is_empty() && key.chars().all(plain)).then(|| (key.to_owned(), value))
}

/// How many more brackets a line opens than it closes, those in strings and comments aside.
fn opened(line: &str) -> i32 {
    let (mut open, mut quote) = (0, None);
    for c in line.chars() {
        match (quote, c) {
            (Some(end), _) => quote = (c != end).then_some(end),
            (None, '"' | '\'') => quote = Some(c),
            (None, '[' | '{') => open += 1,
            (None, ']' | '}') => open -= 1,
            (None, '#') => break,
            _ => {}
        }
    }
    open
}

/// What a value says, when it is a string.
pub(super) fn text(value: &str) -> Option<String> {
    for quotes in ["\"\"\"", "'''", "\"", "'"] {
        let Some(rest) = value.trim_start().strip_prefix(quotes) else {
            continue;
        };
        let escapes = quotes.starts_with('"');
        let mut out = String::new();
        let mut rest = rest;
        while let Some(c) = rest.chars().next() {
            if rest.starts_with(quotes) {
                return Some(out);
            }
            rest = rest.get(c.len_utf8()..)?;
            if c != '\\' || !escapes {
                out.push(c);
                continue;
            }
            let next = rest.chars().next()?;
            rest = rest.get(next.len_utf8()..)?;
            match next {
                'n' | 't' | 'r' | '\n' => out.push(' '),
                '"' | '\\' => out.push(next),
                other => out.extend(['\\', other]),
            }
        }
        return None;
    }
    None
}
