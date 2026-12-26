//! The HTML in a document, as far as read-me files use it: pictures, links, headings, lists and
//! text. It is written again as Markdown. What has no counterpart there goes, and its text stays.

use std::fmt::Write as _;

use memchr::{memchr, memmem};

use super::pictures::Pictures;

/// The elements of HTML. Something else between angle brackets, like the `<name>` of a command,
/// is text.
const ELEMENTS: &[&str] = &[
    "a",
    "abbr",
    "address",
    "area",
    "article",
    "aside",
    "audio",
    "b",
    "base",
    "bdi",
    "bdo",
    "big",
    "blockquote",
    "body",
    "br",
    "button",
    "canvas",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "colgroup",
    "data",
    "datalist",
    "dd",
    "del",
    "details",
    "dfn",
    "dialog",
    "div",
    "dl",
    "dt",
    "em",
    "embed",
    "fieldset",
    "figcaption",
    "figure",
    "font",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "i",
    "iframe",
    "img",
    "input",
    "ins",
    "kbd",
    "label",
    "legend",
    "li",
    "link",
    "main",
    "map",
    "mark",
    "menu",
    "meta",
    "meter",
    "nav",
    "nobr",
    "noscript",
    "object",
    "ol",
    "optgroup",
    "option",
    "output",
    "p",
    "param",
    "picture",
    "pre",
    "progress",
    "q",
    "rp",
    "rt",
    "ruby",
    "s",
    "samp",
    "script",
    "section",
    "select",
    "small",
    "source",
    "span",
    "strike",
    "strong",
    "style",
    "sub",
    "summary",
    "sup",
    "svg",
    "table",
    "tbody",
    "td",
    "template",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "time",
    "title",
    "tr",
    "track",
    "tt",
    "u",
    "ul",
    "var",
    "video",
    "wbr",
];

/// A tag, with its name in small letters.
pub(super) struct Tag {
    pub(super) name: String,
    pub(super) is_end: bool,
    attributes: Vec<(String, String)>,
}

impl Tag {
    /// Reads what stands between the angle brackets. `None` for what is no tag.
    fn read(inside: &str) -> Option<Self> {
        let is_end = inside.starts_with('/');
        let inside = inside.strip_prefix('/').unwrap_or(inside);
        let is_part = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
        let length = inside.bytes().take_while(|byte| is_part(*byte)).count();
        let (name, mut rest) = inside.split_at_checked(length)?;
        if !name.starts_with(|first: char| first.is_ascii_alphabetic())
            || !(rest.is_empty()
                || rest.starts_with(|next: char| next == '/' || next.is_whitespace()))
        {
            return None;
        }
        let mut attributes = Vec::new();
        loop {
            rest = rest.trim_start_matches(|letter: char| letter == '/' || letter.is_whitespace());
            let end = rest.find(|letter: char| letter == '=' || letter.is_whitespace());
            let Some((key, after)) = rest.split_at_checked(end.unwrap_or(rest.len())) else {
                break;
            };
            let (value, after) = match after.trim_start().strip_prefix('=') {
                Some(value) => split_value(value.trim_start()),
                None => ("", after),
            };
            if key.is_empty() && value.is_empty() {
                break;
            }
            attributes.push((key.to_ascii_lowercase(), decoded(value)));
            rest = after;
        }
        Some(Self {
            name: name.to_ascii_lowercase(),
            is_end,
            attributes,
        })
    }

    /// The one tag that a piece of inline HTML is.
    pub(super) fn only(html: &str) -> Option<Self> {
        Self::read(html.strip_prefix('<')?.strip_suffix('>')?)
    }

    pub(super) fn is_known(&self) -> bool {
        ELEMENTS.binary_search(&self.name.as_str()).is_ok()
    }

    pub(super) fn get(&self, key: &str) -> Option<&str> {
        let found = self.attributes.iter().find(|(name, _)| name == key);
        found
            .map(|(_, value)| value.trim())
            .filter(|value| !value.is_empty())
    }

    /// The name that links to this place use.
    pub(super) fn anchor(&self) -> Option<&str> {
        self.get("id")
            .or_else(|| self.get("name").filter(|_| self.name == "a"))
    }
}

/// The value at the start of what follows an equals sign, and the rest.
fn split_value(text: &str) -> (&str, &str) {
    for quote in ['"', '\''] {
        if let Some(text) = text.strip_prefix(quote) {
            return text.split_once(quote).unwrap_or((text, ""));
        }
    }
    text.split_at_checked(text.find(char::is_whitespace).unwrap_or(text.len()))
        .unwrap_or_default()
}

/// The entities that addresses and code have. The parser of Markdown knows the others.
fn decoded(text: &str) -> String {
    let text = text
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"");
    text.replace("&#39;", "'").replace("&amp;", "&")
}

/// The longest run of backticks in a text.
pub(super) fn backticks(text: &str) -> usize {
    let mut runs = text.split(|letter| letter != '`').map(str::len);
    runs.by_ref().max().unwrap_or(0)
}

/// Text in which no letter means anything to Markdown. Entities still do.
pub(super) fn plain(text: &str, is_line_start: bool) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    for (at, letter) in text.char_indices() {
        // Not by a backslash: with one, a bracket would begin a formula.
        let means = match letter {
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '~' | '$' | '|' => true,
            '#' | '>' | '-' | '+' | '=' | ':' => is_line_start && at == 0,
            '.' | ')' => is_line_start && at == digits && digits > 0,
            _ => false,
        };
        if means {
            let _ = write!(out, "&#{};", u32::from(letter));
        } else {
            out.push(letter);
        }
    }
    out
}

/// A picture in Markdown.
pub(super) fn picture(source: &str, description: &str) -> String {
    let description = description.split_whitespace().collect::<Vec<_>>().join(" ");
    format!(
        "![{}]({})",
        plain(&description.replace('&', "&amp;"), false),
        target(source)
    )
}

/// The address of a link or a picture, as it stands in the parentheses.
pub(super) fn target(address: &str) -> String {
    let mut out = String::from("<");
    for letter in address.chars() {
        match letter {
            '<' | '>' | '\\' | '&' => {
                let _ = write!(out, "&#{};", u32::from(letter));
            }
            _ if letter.is_control() => {}
            _ => out.push(letter),
        }
    }
    out.push('>');
    out
}

enum Token<'a> {
    Text(&'a str),
    Tag(Tag),
}

/// Takes HTML apart, in one pass whatever is in it.
struct Tokens<'a> {
    rest: &'a str,
    /// There was a tag with an open quote: from there on, quotes are not heeded.
    is_loose: bool,
    /// No tag ends any more: the rest is text.
    is_over: bool,
}

impl<'a> Tokens<'a> {
    fn new(rest: &'a str) -> Self {
        Self {
            rest,
            is_loose: false,
            is_over: false,
        }
    }

    fn take(&mut self, length: usize) -> &'a str {
        let (taken, rest) = self
            .rest
            .split_at_checked(length)
            .unwrap_or((self.rest, ""));
        self.rest = rest;
        taken
    }

    /// Where the tag ends that begins here.
    fn tag_end(&mut self) -> Option<usize> {
        let bytes = self.rest.as_bytes();
        if !self.is_loose {
            let mut quote = None;
            for (at, byte) in bytes.iter().enumerate() {
                match (quote, byte) {
                    (None, b'>') => return Some(at + 1),
                    (None, b'"' | b'\'') => quote = Some(byte),
                    (Some(open), _) if open == byte => quote = None,
                    _ => {}
                }
            }
            self.is_loose = true;
        }
        let end = memchr(b'>', bytes).map(|at| at + 1);
        self.is_over = end.is_none();
        end
    }

    /// Goes to where an element ends that has nothing to show, or something of its own kind.
    fn until_end_of(&mut self, name: &str) -> &'a str {
        let bytes = self.rest.as_bytes();
        let end = memmem::find_iter(bytes, b"</").find(|at| {
            let after = bytes.get(at + 2..at + 2 + name.len());
            after.is_some_and(|after| after.eq_ignore_ascii_case(name.as_bytes()))
        });
        self.take(end.unwrap_or(bytes.len()))
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let next = memchr(b'<', self.rest.as_bytes()).filter(|_| !self.is_over);
            let start = next.unwrap_or(self.rest.len());
            if start > 0 {
                return Some(Token::Text(self.take(start)));
            }
            if self.rest.is_empty() {
                return None;
            }
            if self.rest.starts_with("<!--") {
                let end = memmem::find(self.rest.as_bytes(), b"-->");
                self.take(end.map_or(self.rest.len(), |at| at + 3));
                continue;
            }
            let is_remark = self.rest.starts_with("<!") || self.rest.starts_with("<?");
            let begins = self
                .rest
                .as_bytes()
                .get(1)
                .is_some_and(|next| next.is_ascii_alphabetic() || *next == b'/' || is_remark);
            let Some(end) = begins.then(|| self.tag_end()).flatten() else {
                return Some(Token::Text(self.take(1)));
            };
            let whole = self.take(end);
            if is_remark {
                continue;
            }
            return Some(match Tag::only(whole).filter(Tag::is_known) {
                Some(tag) => Token::Tag(tag),
                None => Token::Text(whole),
            });
        }
    }
}

/// A block of HTML as Markdown.
#[derive(Default)]
pub(super) struct Written {
    /// Without an empty line at its start or end.
    pub(super) text: String,
    /// The names that places in it were given.
    pub(super) anchors: Vec<String>,
    /// The texts of its headings.
    pub(super) headings: Vec<String>,
}

pub(super) fn to_markdown(html: &str, pictures: &mut Pictures<'_>) -> Written {
    let mut tokens = Tokens::new(html);
    let mut writer = Writer::default();
    while let Some(token) = tokens.next() {
        let tag = match token {
            Token::Text(text) => {
                writer.text(text);
                continue;
            }
            Token::Tag(tag) => tag,
        };
        if !tag.is_end {
            writer
                .out
                .anchors
                .extend(tag.anchor().map(str::to_lowercase));
        }
        match tag.name.as_str() {
            "script" | "style" | "svg" | "template" | "title" if !tag.is_end => {
                tokens.until_end_of(&tag.name);
            }
            "pre" if !tag.is_end => {
                let code = tokens.until_end_of("pre");
                writer.code(code);
            }
            "img" => {
                if let Some(source) = tag.get("src") {
                    writer.picture(source, tag.get("alt").unwrap_or_default(), pictures);
                }
            }
            _ => writer.tag(&tag),
        }
    }
    writer.end_paragraph();
    writer.out
}

#[derive(Default)]
struct Writer {
    out: Written,
    /// The paragraph that is being written.
    paragraph: String,
    /// There is more on its last line than the mark of a heading or a list.
    line_has_text: bool,
    /// The text of the heading that it is.
    heading: Option<String>,
    is_item: bool,
    link: Option<String>,
    is_bold: bool,
    is_slanted: bool,
    is_code: bool,
}

impl Writer {
    fn end_paragraph(&mut self) {
        let paragraph = self
            .paragraph
            .trim_end_matches(['\\', '\n', ' '])
            .trim_start();
        if !paragraph.trim_matches(['#', '-', ' ']).is_empty() {
            let is_item = paragraph.starts_with("- ");
            let is_list = is_item && self.is_item;
            self.is_item = is_item;
            let paragraph = paragraph.to_owned();
            self.block(&paragraph, if is_list { "\n" } else { "\n\n" });
        }
        self.paragraph.clear();
        self.line_has_text = false;
        self.out.headings.extend(self.heading.take());
    }

    fn block(&mut self, block: &str, apart: &str) {
        if !self.out.text.is_empty() {
            self.out.text.push_str(apart);
        }
        self.out.text.push_str(block);
    }

    fn space(&mut self) {
        if !self.paragraph.is_empty() && !self.paragraph.ends_with([' ', '\n']) {
            self.paragraph.push(' ');
        }
    }

    fn text(&mut self, text: &str) {
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if words.is_empty() || text.starts_with(char::is_whitespace) {
            self.space();
        }
        if words.is_empty() {
            return;
        }
        if let Some(heading) = &mut self.heading {
            heading.push_str(if heading.is_empty() { "" } else { " " });
            heading.push_str(&decoded(&words));
        }
        let begins = words.starts_with(char::is_alphanumeric);
        // Only then the stars are sure to be read as what they are meant for.
        let is_plain = begins && words.ends_with(char::is_alphanumeric);
        let written = if self.is_code && !words.contains(['`', '&']) {
            format!("`{words}`")
        } else {
            plain(&words, !self.line_has_text && self.link.is_none())
        };
        self.line_has_text = true;
        let stars = match (self.is_bold && is_plain, self.is_slanted && is_plain) {
            (true, true) => "***",
            (true, false) => "**",
            (false, true) => "*",
            (false, false) => "",
        };
        let written = format!("{stars}{written}{stars}");
        match &self.link {
            Some(address) => {
                let _ = write!(self.paragraph, "[{written}]({})", target(address));
            }
            None => self.paragraph.push_str(&written),
        }
        if text.ends_with(char::is_whitespace) {
            self.space();
        }
    }

    fn picture(&mut self, source: &str, description: &str, pictures: &mut Pictures<'_>) {
        let is_there = pictures.add(source, self.link.as_deref());
        match &self.link {
            // What is not there is a link all the same.
            Some(_) if !is_there => {
                self.text(if description.is_empty() {
                    "picture"
                } else {
                    description
                });
            }
            _ => {
                self.space();
                self.paragraph.push_str(&picture(source, description));
                self.line_has_text = true;
            }
        }
    }

    fn code(&mut self, html: &str) {
        self.end_paragraph();
        let mut code = String::new();
        for token in Tokens::new(html) {
            if let Token::Text(text) = token {
                code.push_str(&decoded(text));
            }
        }
        let code = code.trim_matches('\n');
        if !code.trim().is_empty() {
            let fence = "`".repeat(backticks(code).max(2) + 1);
            self.is_item = false;
            self.block(&format!("{fence}\n{code}\n{fence}"), "\n\n");
        }
    }

    fn tag(&mut self, tag: &Tag) {
        let begins = !tag.is_end;
        match tag.name.as_str() {
            "a" => self.link = tag.get("href").filter(|_| begins).map(str::to_owned),
            "b" | "strong" => self.is_bold = begins,
            "i" | "em" => self.is_slanted = begins,
            "code" | "kbd" | "samp" | "tt" => self.is_code = begins,
            "td" | "th" => self.space(),
            "br" | "tr" | "dt" | "dd" if self.heading.is_some() || !self.line_has_text => {
                self.space();
            }
            "br" | "tr" | "dt" | "dd" => {
                self.paragraph.truncate(self.paragraph.trim_end().len());
                self.paragraph.push_str("\\\n");
                self.line_has_text = false;
            }
            "hr" => {
                self.end_paragraph();
                self.is_item = false;
                self.block("***", "\n\n");
            }
            "li" => {
                self.end_paragraph();
                self.paragraph.push_str(if begins { "- " } else { "" });
            }
            "summary" => {
                self.end_paragraph();
                self.is_bold = begins;
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.end_paragraph();
                if begins {
                    let level = tag.name.trim_start_matches('h').parse().unwrap_or(1);
                    self.paragraph = "#".repeat(level) + " ";
                    self.heading = Some(String::new());
                }
            }
            // A picture beside a title is in the title, and a paragraph in a list in its item.
            "div" | "p" if !self.line_has_text => {}
            "address" | "article" | "aside" | "blockquote" | "center" | "details" | "div"
            | "dl" | "figcaption" | "figure" | "footer" | "header" | "main" | "nav" | "ol"
            | "p" | "section" | "table" | "ul" => self.end_paragraph(),
            _ => {}
        }
    }
}
