//! The colours of code: which bytes of a text are a word of the language, a string, a comment.

use std::ops::Range;

use maia_theme::Code;
use rune::Color;
use rune_highlights::{Highlighter, Lang, Token};

/// What a part of a text is, as far as there is a colour for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Keyword,
    Kind,
    String,
    Comment,
    Number,
    Function,
    Property,
    Meta,
}

impl Part {
    fn of(token: Token) -> Option<Self> {
        let name = token.name();
        let first = name.split('.').next().unwrap_or(name);
        Some(match first {
            "keyword" | "tag" => Self::Keyword,
            "type" | "constructor" | "enum" | "variant" | "namespace" => Self::Kind,
            "string" | "character" => Self::String,
            "comment" => Self::Comment,
            "number" | "boolean" | "constant" => Self::Number,
            "function" => Self::Function,
            "property" | "attribute" | "label" | "field" => Self::Property,
            "preproc" | "title" | "link_uri" | "link_text" | "emphasis" => Self::Meta,
            _ => return None,
        })
    }

    fn color(self, code: &Code) -> Color {
        match self {
            Self::Keyword => code.keyword,
            Self::Kind => code.kind,
            Self::String => code.string,
            Self::Comment => code.comment,
            Self::Number => code.number,
            Self::Function => code.function,
            Self::Property => code.property,
            Self::Meta => code.meta,
        }
    }
}

struct Run {
    start: u32,
    length: u16,
    part: Part,
}

/// The parts of one text that have a colour.
#[derive(Default)]
pub struct Colours(Vec<Run>);

impl Colours {
    /// Looks for them in `text`. It takes a while for a long one.
    pub fn read(text: &str, language: Option<&str>) -> Self {
        let Some(language) = language.and_then(Lang::from_name) else {
            return Self::default();
        };
        let found = Highlighter::new().highlight(language, text);
        let mut runs: Vec<Run> = Vec::with_capacity(found.len());
        for (bytes, token) in found {
            let Some(part) = Part::of(token) else {
                continue;
            };
            let mut start = bytes.start;
            // A long comment is several runs.
            while start < bytes.end {
                let length = (bytes.end - start).min(usize::from(u16::MAX));
                runs.push(Run {
                    start: start as u32,
                    length: length as u16,
                    part,
                });
                start += length;
            }
        }
        Self(runs)
    }

    /// Those that touch `bytes`, in order, cut to them.
    pub fn within<'a>(
        &'a self,
        bytes: Range<usize>,
        code: &'a Code,
    ) -> impl Iterator<Item = (Range<usize>, Color)> + 'a {
        let end_of = |run: &Run| run.start as usize + usize::from(run.length);
        let first = self.0.partition_point(|run| end_of(run) <= bytes.start);
        let rest = self.0.iter().skip(first);
        rest.take_while(move |run| (run.start as usize) < bytes.end)
            .map(move |run| {
                let part = (run.start as usize).max(bytes.start)..end_of(run).min(bytes.end);
                (part, run.part.color(code))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_the_language_have_a_colour_of_their_own() {
        let text = "fn main() {\n    // why\n    let a = \"b\";\n}\n";
        let colours = Colours::read(text, Some("rust"));
        let code = maia_theme::by_id("").colors().code;
        let at = |word: &str| {
            let start = text.find(word).unwrap();
            colours.within(start..start + word.len(), &code).next()
        };
        assert_eq!(at("fn").unwrap().1, code.keyword);
        assert_eq!(at("// why").unwrap().1, code.comment);
        assert_eq!(at("\"b\"").unwrap().1, code.string);
        assert_eq!(at("main").unwrap().1, code.function);
        assert!(Colours::read(text, None).0.is_empty());
    }

    #[test]
    fn a_comment_longer_than_a_run_is_coloured_to_its_end() {
        let text = format!("/*{}*/", "x".repeat(200_000));
        let colours = Colours::read(&text, Some("c"));
        let code = maia_theme::by_id("").colors().code;
        let mut end = 0;
        for (bytes, color) in colours.within(0..text.len(), &code) {
            assert_eq!((bytes.start, color), (end, code.comment));
            end = bytes.end;
        }
        assert_eq!(end, text.len());
    }
}
