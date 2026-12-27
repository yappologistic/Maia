//! What new names are made of.

use std::fmt::Write;

use maia_base::names::extension_at;
use regex_lite::{NoExpand, Regex};

use crate::music::{Tag, Tags};
use crate::rename::Case;

/// What stands for a music tag in the name typed.
pub const TAG_WORDS: [(&str, Tag); 4] = [
    ("{artist}", Tag::Artist),
    ("{title}", Tag::Title),
    ("{track}", Tag::Track),
    ("{album}", Tag::Album),
];

/// The widest number that is filled with zeros; more has no room in a name.
const WIDEST: usize = 200;

/// The rules, as they are typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// The new name without its extension: `#` is a number, as wide as there are of them,
    /// `{name}` the old name, and [`TAG_WORDS`] tags. Empty keeps the names.
    pub name: String,
    /// The first number. 1 when this is none.
    pub start: String,
    /// What is replaced.
    pub find: String,
    /// What it is replaced with; in an expression `$1` is its first group.
    pub replace: String,
    /// What is looked for is a regular expression.
    pub expression: bool,
    /// Capitals matter in what is looked for.
    pub match_case: bool,
    /// How letters are written; as they are when not said.
    pub case: Option<Case>,
}

impl Rules {
    pub(super) fn use_tags(&self) -> bool {
        TAG_WORDS.iter().any(|(word, _)| self.name.contains(word))
    }

    /// The rules, understood; or what is wrong with the expression.
    pub(super) fn maker(&self) -> Result<Maker<'_>, String> {
        let find = if self.find.is_empty() {
            None
        } else {
            let plain = || regex_lite::escape(&self.find);
            let find = if self.expression {
                self.find.clone()
            } else {
                plain()
            };
            let any_case = if self.match_case { "" } else { "(?i)" };
            Some(Regex::new(&format!("{any_case}{find}")).map_err(|error| {
                let error = error.to_string();
                let last = error.lines().last().unwrap_or_default().trim();
                last.strip_prefix("error: ").unwrap_or(last).to_owned()
            })?)
        };
        let typed = !self.name.trim().is_empty();
        Ok(Maker {
            rules: self,
            pieces: typed.then(|| pieces(&self.name)),
            tags: self.use_tags(),
            start: self.start.trim().parse().unwrap_or(1),
            find,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Piece {
    Text(char),
    Name,
    /// So many digits wide.
    Number(usize),
    Tag(Tag),
}

fn pieces(mut pattern: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    'next: while let Some(first) = pattern.chars().next() {
        if let Some(rest) = pattern.strip_prefix("{name}") {
            pieces.push(Piece::Name);
            pattern = rest;
            continue;
        }
        for (word, tag) in TAG_WORDS {
            if let Some(rest) = pattern.strip_prefix(word) {
                pieces.push(Piece::Tag(tag));
                pattern = rest;
                continue 'next;
            }
        }
        let rest = pattern.trim_start_matches('#');
        let width = pattern.len() - rest.len();
        if width > 0 {
            pieces.push(Piece::Number(width.min(WIDEST)));
            pattern = rest;
        } else {
            pieces.push(Piece::Text(first));
            pattern = pattern.strip_prefix(first).unwrap_or_default();
        }
    }
    pieces
}

/// Rules ready to make names.
#[derive(Debug)]
pub(super) struct Maker<'a> {
    rules: &'a Rules,
    /// None to keep the name.
    pieces: Option<Vec<Piece>>,
    /// Some of them are tags.
    tags: bool,
    start: u64,
    find: Option<Regex>,
}

impl Maker<'_> {
    /// The new name of the thing at `index` that is called `old`.
    pub(super) fn name(
        &self,
        old: &str,
        folder: bool,
        index: usize,
        tags: Option<&Tags>,
    ) -> String {
        let (stem, extension) = split(old, folder);
        let mut name = match &self.pieces {
            Some(pieces) => self.fill(pieces, stem, index, tags),
            None => stem.to_owned(),
        };
        if self.tags {
            // A tag that is missing leaves no hole.
            let words: Vec<&str> = name.split_whitespace().collect();
            name = words.join(" ");
        }
        if let Some(find) = &self.find {
            let with = self.rules.replace.as_str();
            let replaced = if self.rules.expression {
                find.replace_all(&name, with)
            } else {
                find.replace_all(&name, NoExpand(with))
            };
            name = replaced.into_owned();
        }
        if let Some(case) = self.rules.case {
            name = case.of(&name);
        }
        name + extension
    }

    fn fill(&self, pieces: &[Piece], stem: &str, index: usize, tags: Option<&Tags>) -> String {
        let mut name = String::new();
        for piece in pieces {
            match piece {
                Piece::Text(char) => name.push(*char),
                Piece::Name => name.push_str(stem),
                Piece::Number(width) => {
                    let number = self.start.saturating_add(index as u64);
                    let _ = write!(name, "{number:0width$}");
                }
                Piece::Tag(tag) => {
                    let value = match tag {
                        Tag::Track => tags.map(Tags::track_number).unwrap_or_default(),
                        _ => tags
                            .map(|tags| tags.get(*tag).to_owned())
                            .unwrap_or_default(),
                    };
                    name.push_str(&value.replace('/', "-"));
                }
            }
        }
        name
    }
}

/// A name and its extension with the dot. A folder has none, however many dots it has.
fn split(name: &str, folder: bool) -> (&str, &str) {
    let extension = extension_at(name.as_bytes());
    if folder || extension == name.len() {
        return (name, "");
    }
    name.split_at(extension - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_has_an_extension() {
        assert_eq!(split("IMG_2041.JPG", false), ("IMG_2041", ".JPG"));
        assert_eq!(split("v1.2", true), ("v1.2", ""));
        assert_eq!(split(".hidden", false), (".hidden", ""));
        assert_eq!(split("ends.", false), ("ends.", ""));
    }

    #[test]
    fn a_name_is_taken_apart_into_what_it_stands_for() {
        let found = pieces("é{name}##{track}{x}#");
        let expected = [
            Piece::Text('é'),
            Piece::Name,
            Piece::Number(2),
            Piece::Tag(Tag::Track),
            Piece::Text('{'),
            Piece::Text('x'),
            Piece::Text('}'),
            Piece::Number(1),
        ];
        assert_eq!(found, expected);
        assert_eq!(pieces(&"#".repeat(100_000)), [Piece::Number(WIDEST)]);
    }
}
