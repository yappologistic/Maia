//! `.env` files: the keys can be read, the values are hidden until they are asked for.

use std::borrow::Cow;
use std::collections::BTreeSet;

use crate::lines::{Lines, shown};
use crate::select::Selection;

/// What stands for a value. It is always as long, so that it says nothing about the value.
pub const MASK: &str = "••••••••";

/// Whether a file of this name has secrets in it.
pub fn is_environment_file(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with(".env.") || name.strip_suffix(".env").is_some()
}

/// What can be shown of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// All of it: it is empty, or a comment.
    Open,
    /// `KEY=value`, which is hidden from this byte on.
    Pair {
        /// Where the key ends.
        key_end: usize,
        /// Where the value begins.
        value: usize,
    },
    /// Nothing: it is inside a value of several lines, or nobody knows what it is.
    Hidden,
}

/// The lines of an environment file, and which of them are shown.
#[derive(Clone, Debug, Default)]
pub struct Environment {
    kinds: Vec<Kind>,
    revealed: BTreeSet<usize>,
    /// Every line is shown.
    pub shows_all: bool,
}

impl Environment {
    /// Finds the values in `lines`, which go to the other functions too.
    pub fn new(lines: &Lines) -> Self {
        let mut inside = None;
        let kinds = lines.iter().map(|line| kind(line, &mut inside));
        Self {
            kinds: kinds.collect(),
            ..Self::default()
        }
    }

    /// What a line is.
    pub fn kind(&self, line: usize) -> Kind {
        self.kinds.get(line).copied().unwrap_or(Kind::Hidden)
    }

    /// Whether a line is shown as it is.
    pub fn is_shown(&self, line: usize) -> bool {
        self.shows_all || self.revealed.contains(&line)
    }

    /// Shows the value on a line, or hides it again.
    pub fn toggle(&mut self, line: usize) {
        if !self.revealed.remove(&line) {
            self.revealed.insert(line);
        }
    }

    /// A line with its value, or the mask.
    pub fn row<'a>(&self, lines: &'a Lines, line: usize) -> Cow<'a, str> {
        match self.masked(lines, line) {
            Cow::Borrowed(line) => shown(line),
            Cow::Owned(line) => Cow::Owned(shown(&line).into_owned()),
        }
    }

    fn masked<'a>(&self, lines: &'a Lines, line: usize) -> Cow<'a, str> {
        let text = lines.line(line);
        match self.kind(line) {
            _ if self.is_shown(line) => Cow::Borrowed(text),
            Kind::Pair { value, .. } if value < text.len() => {
                Cow::Owned(format!("{}{MASK}", text.get(..value).unwrap_or_default()))
            }
            Kind::Hidden => Cow::Borrowed(MASK),
            Kind::Pair { .. } | Kind::Open => Cow::Borrowed(text),
        }
    }

    /// The selected text as it is shown: what is hidden is not copied by accident.
    pub fn selected(&self, lines: &Lines, selection: &Selection) -> String {
        selection.text(lines.len(), |line| self.masked(lines, line))
    }
}

/// `inside` is the quote of a value that began on a line before.
fn kind(line: &str, inside: &mut Option<char>) -> Kind {
    if let Some(quote) = *inside {
        if closes(line, quote) {
            *inside = None;
        }
        return Kind::Hidden;
    }
    let text = line.trim_start();
    if text.is_empty() {
        return Kind::Open;
    }
    if let Some(comment) = text.strip_prefix('#') {
        // A pair that was switched off is as secret as one that is on.
        return match pair(line, comment.trim_start(), &['=']) {
            Some((pair, _)) => pair,
            None => Kind::Open,
        };
    }
    let Some((pair, value)) = pair(line, text, &['=', ':']) else {
        return Kind::Hidden;
    };
    let mut rest = value.chars();
    *inside = rest
        .next()
        .filter(|quote| matches!(quote, '"' | '\'' | '`'))
        .filter(|&quote| !closes(rest.as_str(), quote));
    pair
}

/// The key at the start of `text`, which is the end of `line`, and its value.
fn pair<'a>(line: &str, text: &'a str, signs: &[char]) -> Option<(Kind, &'a str)> {
    let text = text.strip_prefix("export ").map_or(text, str::trim_start);
    let is_key = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
    let after = text.trim_start_matches(is_key);
    if after.len() == text.len() {
        return None;
    }
    let value = after.trim_start().strip_prefix(signs)?.trim_start();
    let pair = Kind::Pair {
        key_end: line.len() - after.len(),
        value: line.len() - value.len(),
    };
    Some((pair, value))
}

/// Whether the quote ends in `text`. In double quotes a backslash takes the next one's meaning.
fn closes(text: &str, quote: char) -> bool {
    let mut is_escaped = false;
    text.chars().any(|character| {
        let ends = character == quote && !is_escaped;
        is_escaped = quote == '"' && character == '\\' && !is_escaped;
        ends
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "# settings\nexport API_KEY=sk-live-1\n\nDATABASE_URL: pw@localhost\n\
        MULTI=\"first \\\" line\nTOKEN=second line\nlast\"\nEMPTY=\n  not a pair\n\
        # OLD_KEY = 'sk-old'\n# Note: ask the others\nNEXT='a' # why\n";

    #[test]
    fn values_are_hidden_and_keys_are_not() {
        let lines = Lines::new(FILE);
        let mut file = Environment::new(&lines);
        let row = |file: &Environment, line| file.row(&lines, line).into_owned();
        let rows: Vec<_> = (0..lines.len()).map(|line| row(&file, line)).collect();
        let expected = [
            "# settings".to_owned(),
            format!("export API_KEY={MASK}"),
            String::new(),
            format!("DATABASE_URL: {MASK}"),
            format!("MULTI={MASK}"),
            MASK.to_owned(),
            MASK.to_owned(),
            "EMPTY=".to_owned(),
            MASK.to_owned(),
            format!("# OLD_KEY = {MASK}"),
            "# Note: ask the others".to_owned(),
            format!("NEXT={MASK}"),
        ];
        assert_eq!(rows, expected);
        assert_eq!(
            file.kind(1),
            Kind::Pair {
                key_end: 14,
                value: 15
            }
        );
        assert_eq!(row(&file, 99), MASK);

        file.toggle(1);
        assert_eq!(row(&file, 1), "export API_KEY=sk-live-1");
        let copied = file.selected(&lines, &Selection::ALL);
        assert!(copied.contains("sk-live-1") && !copied.contains("pw@localhost"));
        file.toggle(1);
        assert!(!file.is_shown(1));
        file.shows_all = true;
        assert_eq!(file.selected(&lines, &Selection::ALL), FILE.trim_end());
    }

    #[test]
    fn a_quote_ends_at_the_next_one_that_is_not_escaped() {
        let double = [
            ("a\"", true),
            ("ab\" c", true),
            ("a\\\"", false),
            ("a\\\\\"", true),
            ("a'", false),
        ];
        for (text, ends) in double {
            assert_eq!(closes(text, '"'), ends, "{text}");
        }
        assert!(closes("a\\'", '\''), "nothing is escaped in single quotes");
    }

    #[test]
    fn environment_files_are_known_by_name() {
        for name in [".env", ".env.local", "prod.env", ".ENV"] {
            assert!(is_environment_file(name), "{name}");
        }
        for name in ["env", ".envrc", "my.environment", "a.env.txt"] {
            assert!(!is_environment_file(name), "{name}");
        }
    }
}
