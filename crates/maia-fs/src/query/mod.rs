//! The language of the filter, which smart folders keep too.
//!
//! Plain words are a fuzzy search of the name and of the path below the folder. The rest are
//! conditions: `size>100M`, `modified<7d`, `created:today`, `accessed>1y`, `tag:red`,
//! `type:pictures,videos`, `ext:jpg,png`, `owner:root`, `name:IMG_*`, `*.rs`, `/^img_\d+/` or
//! `re:...`, and a "quoted phrase". Side by side they must all hold; `|` or `OR` between them is
//! either, `-`, `!` or `NOT` before one is not, and in a query with an OR parentheses group.
//! Ages count back from now; dates are local days, months or years.

mod parse;
mod values;
mod words;

use std::borrow::Cow;
use std::cell::OnceCell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use maia_base::work::lock;

use crate::facts::{ByType, Facts};
use crate::fuzzy::{Needle, Scratch};
use crate::kind::Kind;
use crate::listing::Item;

pub use parse::parse;
pub use values::{bounds, size};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Size,
    Modified,
    Created,
    Accessed,
}

#[derive(Debug)]
enum Test {
    All(Vec<Test>),
    Any(Vec<Test>),
    Not(Box<Test>),
    /// The plain words of one group.
    Words(Needle),
    /// Text found as typed. A phrase is part of what is searched for; a word after a NOT is not.
    Has {
        text: String,
        phrase: bool,
    },
    /// Part of the name alone.
    Name(String),
    /// A pattern with `*` and `?` for the whole name, in lower case.
    Glob(Vec<char>),
    /// An expression, and a text that every name it matches holds.
    Expression(regex_lite::Regex, Option<String>),
    /// An expression that is none.
    Never,
    /// A size in bytes or a time in seconds that is in the range.
    Between(Field, Range<i64>),
    Tag(String),
    /// Endings with their dot.
    Endings(Vec<String>),
    Kinds {
        kinds: Vec<Kind>,
        folders: bool,
        files: bool,
        words: DescribedAs,
    },
    Owner(Vec<u32>),
}

/// Words of a type's name ("png image"), and which types were found to have one.
#[derive(Debug, Default)]
struct DescribedAs {
    words: Vec<String>,
    known: Mutex<ByType<bool>>,
}

/// A parsed query.
#[derive(Debug, Default)]
pub struct Filter {
    /// The words searched for, without conditions and what follows a NOT: what is looked for inside
    /// files, and the letters lit in names.
    pub words: String,
    test: Option<Test>,
    has_words: bool,
    conditions: bool,
    /// Where conditions and operators are in the text, in bytes.
    pub conditions_at: Vec<Range<usize>>,
    /// Where patterns that are none are.
    pub mistakes_at: Vec<Range<usize>>,
}

/// What of an item the plain words are looked for in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    /// Its name, then its path below the folder; the better the fit, the earlier it comes.
    NameAndPath,
    /// Its name.
    Name,
    /// Nothing: they are looked for inside the files.
    Nothing,
}

/// What a query is tested with.
pub struct With<'a> {
    /// The folder the items are below.
    pub root: &'a Path,
    /// Who knows the rest.
    pub facts: &'a dyn Facts,
    /// Where the words are looked for.
    pub search: Search,
    /// Only names are known yet, so conditions on the rest stay open.
    pub only_names: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    No,
    Yes(i32),
    /// It takes more than is known.
    Open,
}

impl From<bool> for Answer {
    fn from(yes: bool) -> Self {
        if yes { Self::Yes(0) } else { Self::No }
    }
}

impl Filter {
    /// Whether it asks for nothing.
    pub fn is_empty(&self) -> bool {
        self.test.is_none()
    }

    /// Whether there is more to it than plain words.
    pub fn has_conditions(&self) -> bool {
        self.conditions
    }

    /// Whether better fits come first.
    pub fn is_ranked(&self, search: Search) -> bool {
        self.has_words && search == Search::NameAndPath
    }

    /// How well `item` fits when it matches.
    /// `scratch` is memory for one item after another; each thread has its own.
    pub fn score(&self, item: &Item<'_>, with: &With<'_>, scratch: &mut Scratch) -> Option<i32> {
        let Some(test) = &self.test else {
            return Some(0);
        };
        let one = One {
            item,
            name: OnceCell::new(),
            with,
            ranked: self.is_ranked(with.search),
        };
        match one.answer(test, scratch) {
            Answer::No => None,
            Answer::Yes(score) => Some(score),
            Answer::Open => Some(0),
        }
    }
}

/// One item being tested.
struct One<'a> {
    item: &'a Item<'a>,
    /// Its name in lower case, once a test needs it.
    name: OnceCell<Cow<'a, str>>,
    with: &'a With<'a>,
    ranked: bool,
}

impl One<'_> {
    fn name(&self) -> &str {
        self.name.get_or_init(|| {
            let text = self.item.text();
            let small = |c: char| !c.is_uppercase();
            if text.chars().all(small) {
                text
            } else {
                Cow::Owned(text.to_lowercase())
            }
        })
    }

    fn answer(&self, test: &Test, fuzzy: &mut Scratch) -> Answer {
        match test {
            Test::All(tests) => self.all(tests, fuzzy),
            Test::Any(tests) => self.any(tests, fuzzy),
            Test::Not(test) => match self.answer(test, fuzzy) {
                Answer::Yes(_) => Answer::No,
                Answer::No => Answer::Yes(0),
                Answer::Open => Answer::Open,
            },
            Test::Words(needle) => self.words(needle, fuzzy),
            Test::Has { text, phrase } => self.has(text, *phrase),
            Test::Name(part) => self.name().contains(part.as_str()).into(),
            Test::Glob(pattern) => glob(pattern, self.name()).into(),
            Test::Expression(expression, needed) => {
                let possible = needed
                    .as_ref()
                    .is_none_or(|text| self.name().contains(text));
                (possible && expression.is_match(&self.item.text())).into()
            }
            Test::Never => Answer::No,
            Test::Endings(endings) => {
                let ends = |ending: &String| {
                    self.name().len() > ending.len() && self.name().ends_with(ending.as_str())
                };
                (!self.item.is_folder() && endings.iter().any(ends)).into()
            }
            Test::Kinds {
                kinds,
                folders,
                files,
                words,
            } => {
                if self.item.is_folder() {
                    (*folders).into()
                } else if *files || kinds.contains(&self.item.kind()) {
                    Answer::Yes(0)
                } else if words.words.is_empty() {
                    Answer::No
                } else if self.with.only_names {
                    Answer::Open
                } else {
                    words.fit(self.item, self.with.facts).into()
                }
            }
            Test::Between(..) | Test::Tag(_) | Test::Owner(_) if self.with.only_names => {
                Answer::Open
            }
            Test::Between(field, range) => self
                .value(*field)
                .is_some_and(|v| range.contains(&v))
                .into(),
            Test::Tag(tag) => self
                .with
                .facts
                .has_tag(&|| self.item.path(self.with.root), tag)
                .into(),
            Test::Owner(ids) => ids.contains(&self.item.owner()).into(),
        }
    }

    fn all(&self, tests: &[Test], fuzzy: &mut Scratch) -> Answer {
        let (mut sum, mut open) = (0, false);
        for test in tests {
            match self.answer(test, fuzzy) {
                Answer::No => return Answer::No,
                Answer::Open => open = true,
                Answer::Yes(score) => sum += score,
            }
        }
        if open { Answer::Open } else { Answer::Yes(sum) }
    }

    fn any(&self, tests: &[Test], fuzzy: &mut Scratch) -> Answer {
        let (mut best, mut open) = (None, false);
        for test in tests {
            match self.answer(test, fuzzy) {
                Answer::Yes(score) if !self.ranked => return Answer::Yes(score),
                Answer::Yes(score) => best = best.max(Some(score)),
                Answer::Open => open = true,
                Answer::No => {}
            }
        }
        match best {
            Some(best) => Answer::Yes(best),
            None if open => Answer::Open,
            None => Answer::No,
        }
    }

    /// The item's path below the folder, when it is not simply its name.
    fn below(&self) -> Option<PathBuf> {
        (self.item.depth() > 0).then(|| self.item.path(Path::new("")))
    }

    /// A fit of the name comes before one of the path only.
    fn words(&self, needle: &Needle, fuzzy: &mut Scratch) -> Answer {
        let name = match self.with.search {
            Search::Nothing => return Answer::Yes(0),
            // As written, not in lower case: capitals begin words.
            _ => needle.score(self.item.name(), fuzzy),
        };
        let mut best = name.map(|score| score + 40);
        if self.with.search == Search::NameAndPath
            && let Some(below) = self.below()
        {
            best = best.max(needle.score(below.as_os_str().as_encoded_bytes(), fuzzy));
        }
        best.map_or(Answer::No, Answer::Yes)
    }

    fn has(&self, text: &str, phrase: bool) -> Answer {
        if phrase && self.with.search == Search::Nothing {
            return Answer::Yes(0);
        }
        let in_path = || {
            let below = self.below();
            below.is_some_and(|path| path.to_string_lossy().to_lowercase().contains(text))
        };
        (self.name().contains(text) || self.with.search != Search::Name && in_path()).into()
    }

    fn value(&self, field: Field) -> Option<i64> {
        let seconds = |time: i64| time.div_euclid(1_000_000_000);
        match field {
            Field::Size if self.item.is_folder() => {
                let size = self
                    .with
                    .facts
                    .total(&|| self.item.path(self.with.root))?
                    .size;
                i64::try_from(size).ok()
            }
            Field::Size => i64::try_from(self.item.size()).ok(),
            Field::Modified => self.item.modified().map(seconds),
            Field::Created => self.item.created().map(seconds),
            Field::Accessed => self.item.accessed().map(seconds),
        }
    }
}

impl DescribedAs {
    fn fit(&self, item: &Item<'_>, facts: &dyn Facts) -> bool {
        lock(&self.known).of(item, facts, || {
            let name = facts.type_name(item).to_lowercase();
            self.words.iter().any(|word| name.contains(word.as_str()))
        })
    }
}

/// `*` for any run of letters, `?` for one. Both sides are in lower case.
fn glob(pattern: &[char], name: &str) -> bool {
    let mut left = pattern;
    let mut letters = name.chars();
    // Where to go on from when what follows the last `*` turns out not to fit.
    let mut retry: Option<(&[char], std::str::Chars<'_>)> = None;
    loop {
        let before = letters.clone();
        let Some(letter) = letters.next() else {
            return left.iter().all(|&p| p == '*');
        };
        match left.split_first() {
            Some(('*', rest)) => {
                left = rest;
                letters = before;
                retry = Some((left, letters.clone()));
            }
            Some((&p, rest)) if p == '?' || p == letter => left = rest,
            _ => {
                let Some((after_star, from)) = &mut retry else {
                    return false;
                };
                from.next();
                left = after_star;
                letters = from.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests;
