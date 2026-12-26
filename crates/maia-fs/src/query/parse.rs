//! The query's text made into a test.

use std::ops::Range;

use super::values::{age, size, span};
use super::words::{Stretch, Token, cut};
use super::{DescribedAs, Field, Filter, Test};
use crate::fuzzy::Needle;
use crate::kind::Kind;

/// Groups inside groups. Nobody types so many; a pasted text might have them.
const DEEPEST: usize = 64;

/// Parses `text`. Ages count back from `now`, in seconds since 1970. `user` gives the numbers of
/// the users with a name.
pub fn parse(text: &str, now: i64, user: &dyn Fn(&str) -> Vec<u32>) -> Filter {
    let mut parser = Parser {
        text,
        stretches: cut(text),
        at: 0,
        depth: 0,
        now,
        user,
        filter: Filter::default(),
        said: Vec::new(),
    };
    // A `)` with nothing open is passed over.
    let mut parts = Vec::new();
    loop {
        parts.extend(parser.any(false));
        if parser.at >= parser.stretches.len() {
            break;
        }
        parser.at += 1;
    }
    let mut filter = parser.filter;
    filter.test = together(parts, Test::All);
    filter.words = parser.said.join(" ");
    filter.conditions_at.sort_unstable_by_key(|at| at.start);
    filter
}

/// Nothing, the one there is, or all of them.
fn together(mut tests: Vec<Test>, all: fn(Vec<Test>) -> Test) -> Option<Test> {
    if tests.len() > 1 {
        Some(all(tests))
    } else {
        tests.pop()
    }
}

/// What one term came to.
enum Term {
    /// A plain word, and where it is.
    Word(usize, usize),
    Test(Test),
}

/// An expression that is none.
struct Mistake;

struct Parser<'a> {
    text: &'a str,
    stretches: Vec<Stretch>,
    at: usize,
    depth: usize,
    now: i64,
    user: &'a dyn Fn(&str) -> Vec<u32>,
    filter: Filter,
    /// The words and phrases searched for, in order.
    said: Vec<String>,
}

impl<'a> Parser<'a> {
    fn slice(&self, from: usize, to: usize) -> &'a str {
        self.text.get(from..to).unwrap_or_default()
    }

    fn peek(&self) -> Option<Token> {
        self.stretches.get(self.at).map(|stretch| stretch.0)
    }

    /// Passes over an operator.
    fn operator(&mut self) {
        if let Some(&(_, from, to)) = self.stretches.get(self.at) {
            self.filter.conditions_at.push(from..to);
        }
        self.filter.conditions = true;
        self.at += 1;
    }

    /// Alternatives. An empty one, as while typing "a |", is left out.
    fn any(&mut self, negated: bool) -> Option<Test> {
        let mut tests = Vec::new();
        loop {
            tests.extend(self.all(negated));
            if self.peek() != Some(Token::Or) {
                return together(tests, Test::Any);
            }
            self.operator();
        }
    }

    /// Terms side by side. Their plain words are one fuzzy search; inside a NOT each is looked for
    /// as typed, since a fuzzy one would rule out half the folder.
    fn all(&mut self, negated: bool) -> Option<Test> {
        let (mut tests, mut words) = (Vec::new(), Vec::new());
        while !matches!(self.peek(), None | Some(Token::Or | Token::Close)) {
            match self.term(negated) {
                Some(Term::Word(from, to)) if negated => tests.push(self.typed(from, to)),
                Some(Term::Word(from, to)) => words.push(self.slice(from, to)),
                Some(Term::Test(test)) => tests.push(test),
                None => {}
            }
        }
        if !words.is_empty() {
            self.filter.has_words = true;
            tests.push(Test::Words(Needle::new(&words.join(" "))));
        }
        // The cheap ones first: most items fail one of them.
        tests.sort_by_key(cost);
        together(tests, Test::All)
    }

    fn typed(&self, from: usize, to: usize) -> Test {
        Test::Has {
            text: self.slice(from, to).to_lowercase(),
            phrase: false,
        }
    }

    fn term(&mut self, negated: bool) -> Option<Term> {
        let &(token, from, to) = self.stretches.get(self.at)?;
        if self.depth >= DEEPEST {
            self.at += 1;
            return None;
        }
        self.depth += 1;
        let term = match token {
            Token::Not => {
                self.operator();
                self.not(negated)
            }
            Token::Open => {
                self.operator();
                let inside = self.any(negated);
                if self.peek() == Some(Token::Close) {
                    self.operator();
                }
                inside.map(Term::Test)
            }
            Token::Word => {
                self.at += 1;
                Some(self.word(from, to, negated))
            }
            Token::Or | Token::Close => None,
        };
        self.depth -= 1;
        term
    }

    fn not(&mut self, negated: bool) -> Option<Term> {
        if matches!(self.peek(), None | Some(Token::Or | Token::Close)) {
            return None;
        }
        let test = match self.term(!negated)? {
            Term::Word(from, to) => self.typed(from, to),
            Term::Test(test) => test,
        };
        Some(Term::Test(Test::Not(Box::new(test))))
    }

    fn word(&mut self, from: usize, to: usize, negated: bool) -> Term {
        let word = self.slice(from, to);
        let Some(test) = self.condition(word) else {
            if negated {
                self.filter.conditions_at.push(from..to);
            } else {
                self.said.push(word.to_owned());
            }
            return Term::Word(from, to);
        };
        self.filter.conditions = true;
        let Ok(test) = test else {
            self.filter.mistakes_at.push(from..to);
            return Term::Test(Test::Never);
        };
        self.filter.conditions_at.push(from..to);
        Term::Test(match test {
            Test::Has { text, .. } => {
                // A phrase is searched for, like the words, unless it is ruled out.
                if !negated {
                    self.said.push(word.replace('"', ""));
                }
                Test::Has {
                    text,
                    phrase: !negated,
                }
            }
            test => test,
        })
    }

    /// The condition a word is, or `None` for a plain word.
    fn condition(&self, word: &str) -> Option<Result<Test, Mistake>> {
        if let Some(inside) = word
            .strip_prefix('/')
            .and_then(|rest| rest.strip_suffix('/'))
            && !inside.is_empty()
        {
            return Some(expression(inside));
        }
        if let Some((key, value)) = word.split_once(':') {
            let value = value.replace('"', "");
            if !value.trim().is_empty()
                && let Some(test) = self.keyed(&key.to_ascii_lowercase(), &value)
            {
                return Some(test);
            }
        }
        if let Some((field, range)) = compared(word, self.now) {
            return Some(Ok(Test::Between(field, range)));
        }
        let plain = word.replace('"', "").to_lowercase();
        if word.contains('"') {
            return (!plain.trim().is_empty()).then_some(Ok(Test::Has {
                text: plain,
                phrase: true,
            }));
        }
        word.contains(['*', '?']).then(|| Ok(glob(&plain)))
    }

    fn keyed(&self, key: &str, value: &str) -> Option<Result<Test, Mistake>> {
        let lower = value.to_lowercase();
        let list = || {
            lower
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
        };
        Some(Ok(match key {
            "tag" => Test::Tag(value.to_owned()),
            "re" => return Some(expression(value)),
            "name" if lower.contains(['*', '?']) => glob(&lower),
            "name" => Test::Name(lower),
            "ext" => {
                let ending = |part: &str| format!(".{}", part.trim_start_matches('.'));
                Test::Endings(list().map(ending).collect())
            }
            "type" | "kind" => kinds(list()),
            "owner" | "user" => {
                let numbers = |part: &str| match part.parse() {
                    Ok(number) => vec![number],
                    Err(_) => (self.user)(part),
                };
                Test::Owner(list().flat_map(numbers).collect())
            }
            _ => return None,
        }))
    }
}

fn kinds<'a>(names: impl Iterator<Item = &'a str>) -> Test {
    let (mut kinds, mut folders, mut files, mut words) = (Vec::new(), false, false, Vec::new());
    for name in names {
        match name {
            "folder" | "folders" | "dir" | "dirs" => folders = true,
            "file" | "files" => files = true,
            _ => match kinds_called(name) {
                Some(called) => kinds.extend_from_slice(called),
                None => words.push(name.to_owned()),
            },
        }
    }
    Test::Kinds {
        kinds,
        folders,
        files,
        words: DescribedAs {
            words,
            ..DescribedAs::default()
        },
    }
}

/// The kinds of file a word after `type:` stands for.
pub(crate) fn kinds_called(name: &str) -> Option<&'static [Kind]> {
    Some(match name {
        "pictures" | "picture" | "images" | "image" | "photos" => &[Kind::Picture],
        "documents" | "document" | "docs" => &[
            Kind::Document,
            Kind::Text,
            Kind::Sheet,
            Kind::Slides,
            Kind::Pdf,
            Kind::Book,
        ],
        "pdfs" | "pdf" => &[Kind::Pdf],
        "videos" | "video" | "movies" => &[Kind::Video],
        "music" | "audio" | "sound" => &[Kind::Audio],
        "archives" | "archive" => &[Kind::Archive],
        "code" => &[Kind::Code],
        "text" => &[Kind::Text],
        "spreadsheets" | "sheets" => &[Kind::Sheet],
        "presentations" | "slides" => &[Kind::Slides],
        "books" | "ebooks" => &[Kind::Book],
        "fonts" | "font" => &[Kind::Font],
        "disks" | "disk" => &[Kind::Disk],
        _ => return None,
    })
}

fn expression(pattern: &str) -> Result<Test, Mistake> {
    let built = regex_lite::RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build();
    Ok(Test::Expression(
        built.map_err(|_| Mistake)?,
        literal(pattern),
    ))
}

/// The longest plain text any match of `pattern` must hold, in lower case. Looking for it first
/// saves running the expression on most names. `None` when that is not plain to see.
fn literal(pattern: &str) -> Option<String> {
    if !pattern.is_ascii() || pattern.contains(['|', '(', '[', '{', '\\']) {
        return None;
    }
    let mut runs: Vec<String> = vec![String::new()];
    for letter in pattern.chars() {
        match letter {
            // The letter before may be there or not.
            '*' | '?' => {
                runs.last_mut()?.pop();
                runs.push(String::new());
            }
            '^' | '$' | '.' | '+' => runs.push(String::new()),
            _ => runs.last_mut()?.push(letter.to_ascii_lowercase()),
        }
    }
    runs.into_iter()
        .max_by_key(String::len)
        .filter(|run| run.len() > 1)
}

fn glob(pattern: &str) -> Test {
    Test::Glob(pattern.chars().collect())
}

fn cost(test: &Test) -> u8 {
    match test {
        Test::Between(..) | Test::Endings(_) | Test::Owner(_) | Test::Name(_) | Test::Never => 0,
        Test::Kinds { words, .. } if words.words.is_empty() => 0,
        Test::Words(_) | Test::Has { .. } | Test::Glob(_) => 1,
        Test::Expression(..) | Test::All(_) | Test::Any(_) | Test::Not(_) => 2,
        Test::Tag(_) | Test::Kinds { .. } => 3,
    }
}

/// `size>100M`, `modified<7d`, `created:2026-10`.
fn compared(word: &str, now: i64) -> Option<(Field, Range<i64>)> {
    let (field, rest) = word.split_at(word.find(['>', '<', '=', ':'])?);
    let field = match field.to_ascii_lowercase().as_str() {
        "size" => Field::Size,
        "modified" | "mod" | "date" => Field::Modified,
        "created" => Field::Created,
        "accessed" => Field::Accessed,
        _ => return None,
    };
    let (sign, value) = ["<=", ">=", "<", ">", "=", ":"]
        .into_iter()
        .find_map(|sign| Some((sign, rest.strip_prefix(sign)?)))?;
    let range = if field == Field::Size {
        let bytes = size(value)?;
        compare(sign, bytes, bytes.saturating_add(1), 0)
    } else if let Some(age) = age(value) {
        // An age: newer than it with "<", ":" or "=", older with ">".
        let then = now.saturating_sub(age);
        if sign.starts_with('>') {
            i64::MIN..then
        } else {
            then..i64::MAX
        }
    } else {
        let (from, to) = span(value, now)?;
        compare(sign, from, to, i64::MIN)
    };
    Some((field, range))
}

/// The values that compare like that with one that lasts from `from` to `to`.
fn compare(sign: &str, from: i64, to: i64, least: i64) -> Range<i64> {
    match sign {
        ">" => to..i64::MAX,
        ">=" => from..i64::MAX,
        "<" => least..from,
        "<=" => least..to,
        _ => from..to,
    }
}
