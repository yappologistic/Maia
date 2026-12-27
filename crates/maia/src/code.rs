//! What the parts of code are and which colour each has, the same wherever code is shown.

use maia_theme::Code;
use rune::Color;
use rune_highlights::Token;

/// What a part of a text is, as far as there is a colour for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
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
    pub fn of(token: Token) -> Option<Self> {
        let name = token.name();
        let first = name.split('.').next().unwrap_or(name);
        Some(match first {
            "keyword" | "tag" => Self::Keyword,
            "type" | "constructor" | "enum" | "variant" | "namespace" => Self::Kind,
            "string" | "character" => Self::String,
            "comment" => Self::Comment,
            "number" | "boolean" | "constant" => Self::Number,
            "function" => Self::Function,
            "property" | "attribute" | "label" => Self::Property,
            "preproc" | "title" | "link_uri" | "link_text" | "emphasis" | "embedded" => Self::Meta,
            _ => return None,
        })
    }

    pub fn color(self, code: &Code) -> Color {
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
