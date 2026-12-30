//! A chapter as Markdown: its headings, paragraphs, lists and quotes, and the words of
//! everything else.

use super::xml::{Piece, Tag, pieces, plain};

/// What the words that come next belong to.
#[derive(Default)]
struct Page {
    out: String,
    words: String,
    heading: Option<usize>,
    in_item: bool,
    /// How many quotes, and how many parts that are not shown, are open.
    quotes: usize,
    hidden: usize,
}

impl Page {
    /// Ends the paragraph.
    fn end(&mut self) {
        let words = std::mem::take(&mut self.words);
        let mut words = words.split_whitespace();
        let Some(first) = words.next() else {
            return;
        };
        let mut text = first.to_owned();
        for word in words {
            text.push(' ');
            text.push_str(word);
        }
        if self.quotes > 0 {
            self.out.push_str("> ");
        }
        match self.heading {
            Some(level) => self.out.extend(["#".repeat(level).as_str(), " "]),
            None if self.in_item => self.out.push_str("- "),
            None => {}
        }
        self.out.push_str(&escaped(&text));
        self.out.push_str("\n\n");
    }

    fn tag(&mut self, tag: &Tag<'_>) {
        let level = |up: usize| {
            if tag.closes {
                up.saturating_sub(1)
            } else {
                up + 1
            }
        };
        if matches!(tag.name, "head" | "script" | "style" | "title" | "svg") {
            if !tag.empty {
                self.hidden = level(self.hidden);
            }
            return;
        }
        if self.hidden > 0 {
            return;
        }
        match tag.name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.end();
                let number = tag
                    .name
                    .strip_prefix('h')
                    .and_then(|level| level.parse().ok());
                self.heading = number.filter(|_| !tag.closes && !tag.empty);
            }
            "p" | "div" | "section" | "article" | "tr" | "dt" | "dd" | "figcaption" | "pre"
            | "table" | "ul" | "ol" => self.end(),
            "li" => {
                self.end();
                self.in_item = !tag.closes && !tag.empty;
            }
            "blockquote" => {
                self.end();
                if !tag.empty {
                    self.quotes = level(self.quotes);
                }
            }
            "hr" => {
                self.end();
                self.out.push_str("---\n\n");
            }
            "br" | "td" | "th" => self.words.push(' '),
            _ => {}
        }
    }
}

/// A chapter's XHTML as Markdown.
pub(super) fn markdown(xhtml: &str) -> String {
    let mut page = Page::default();
    for piece in pieces(xhtml) {
        match piece {
            Piece::Tag(tag) => page.tag(&tag),
            Piece::Text(text) if page.hidden == 0 => page.words.push_str(&plain(text)),
            Piece::Text(_) => {}
        }
    }
    page.end();
    page.out
}

/// Text in which Markdown finds nothing to do: no emphasis, code, link or formula, and no list
/// at its start.
pub(super) fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let (number, rest) = text.split_at(digits);
    let numbered = digits > 0 && (rest.starts_with(". ") || rest.starts_with(") "));
    let listed = digits == 0 && (rest.starts_with("- ") || rest.starts_with("+ "));
    out.push_str(number);
    if numbered || listed {
        out.push('\\');
    }
    let mut letters = rest.chars().peekable();
    while let Some(letter) = letters.next() {
        // `&lt;` that somebody wrote about, and not the letter that it stands for.
        let begins_entity = letter == '&'
            && letters
                .peek()
                .is_some_and(|next| next.is_ascii_alphanumeric() || *next == '#');
        let is_mark = matches!(
            letter,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '$' | '#' | '|' | '~'
        );
        if begins_entity || is_mark {
            out.push('\\');
        }
        out.push(letter);
    }
    out
}
