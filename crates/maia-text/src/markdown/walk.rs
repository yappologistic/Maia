//! Goes through a document once and notes what has to be written in another way.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use rune_markdown::{BlockQuoteKind, Event, Options, Parser, Tag, TagEnd};

use super::Edit;
use super::address::heading_name;
use super::html::{self, picture, target};
use super::pictures::{Picture, Pictures};

/// Elements within each other that are looked at in a line. More are no text that anyone wrote.
const MOST_OPEN: usize = 32;

/// Bytes that are written in place of others, in all. What a person writes stays far below it:
/// a task has the largest share, and becomes three times as long. In quotes within quotes a few
/// kilobytes could become gigabytes, for each line has the marks of all of them.
const MOST_WRITTEN: usize = 4 * super::MOST_BYTES;

/// A link that is open, or an element of HTML that is one.
struct Link {
    range: Range<usize>,
    address: String,
    pictures: Vec<(String, String)>,
    /// There is something else in it than pictures.
    has_text: bool,
    /// There is a link in it, which Markdown does not have.
    is_nested: bool,
}

/// An element of HTML within a line that is open.
struct Element {
    name: String,
    range: Range<usize>,
}

/// What was found in a document.
pub(super) struct Done {
    pub(super) edits: Vec<Edit>,
    /// The names of places, and where the outermost block with each of them begins.
    pub(super) places: Vec<(String, usize)>,
    pub(super) pictures: HashMap<String, Picture>,
}

pub(super) struct Walk<'a> {
    text: &'a str,
    /// Where the document proper begins.
    start: usize,
    edits: Vec<Edit>,
    /// What [`MOST_WRITTEN`] leaves for further edits; `None` when it was not enough.
    left: Option<usize>,
    pictures: Pictures<'a>,

    /// How many blocks and spans are open.
    depth: usize,
    /// Where the outermost of them begins.
    outer: usize,
    outer_shows: bool,
    /// Names of places that no block was found for yet.
    names: Vec<String>,
    places: Vec<(String, usize)>,
    heading_names: HashMap<String, usize>,

    heading: Option<String>,
    link: Option<Link>,
    picture: Option<(String, String)>,
    elements: Vec<Element>,
    is_in_table: bool,
    /// A block of HTML that is being read.
    html: String,
    alert: Option<(Range<usize>, &'static str)>,

    /// The number of each, and how many there were.
    footnotes: HashMap<String, usize>,
    footnote_count: usize,
    references: Vec<(Range<usize>, String)>,
    /// Where the list of footnotes began that is not over.
    notes_from: Option<usize>,
}

impl<'a> Walk<'a> {
    pub(super) fn new(
        text: &'a str,
        start: usize,
        edits: Vec<Edit>,
        pictures: Pictures<'a>,
    ) -> Self {
        Self {
            text,
            start,
            edits,
            left: Some(MOST_WRITTEN),
            pictures,
            depth: 0,
            outer: start,
            outer_shows: false,
            names: Vec::new(),
            places: Vec::new(),
            heading_names: HashMap::new(),
            heading: None,
            link: None,
            picture: None,
            elements: Vec::new(),
            is_in_table: false,
            html: String::new(),
            alert: None,
            footnotes: HashMap::new(),
            footnote_count: 0,
            references: Vec::new(),
            notes_from: None,
        }
    }

    pub(super) fn run(&mut self) {
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_GFM;
        let body = self.text.get(self.start..).unwrap_or_default();
        for (event, range) in Parser::new_ext(body, options).into_offset_iter() {
            let range = range.start + self.start..range.end + self.start;
            self.event(event, range);
            if self.left.is_none() {
                break;
            }
        }
    }

    /// Notes an edit, unless there is too much already.
    fn edit(&mut self, edit: Edit) {
        self.take(edit.1.len());
        if self.left.is_some() {
            self.edits.push(edit);
        }
    }

    /// Whether so many bytes more may be written. Ask before making a text that is large.
    fn take(&mut self, bytes: usize) -> bool {
        self.left = self.left.and_then(|left| left.checked_sub(bytes));
        self.left.is_some()
    }

    /// What was found; `None` when it would be too long, and is better shown as it is written.
    pub(super) fn finish(mut self) -> Option<Done> {
        for (range, name) in std::mem::take(&mut self.references) {
            if let Some(number) = self.footnotes.get(&name) {
                let instead = format!("[{}](#footnote-{number})", raised(*number));
                self.edit((range, instead));
            }
        }
        self.left?;
        Some(Done {
            edits: self.edits,
            places: self.places,
            pictures: self.pictures.found(),
        })
    }

    fn event(&mut self, event: Event<'a>, range: Range<usize>) {
        if self.alert.is_some() {
            self.alert(&event, &range);
        }
        match event {
            Event::Start(tag) => {
                if self.depth == 0 {
                    self.outer = self.line_start(range.start);
                    self.outer_shows = matches!(tag, Tag::CodeBlock(_));
                    if !matches!(tag, Tag::FootnoteDefinition(_)) {
                        self.notes_from = None;
                    }
                }
                self.depth += 1;
                self.start_of(tag, range);
            }
            Event::End(tag) => {
                self.end_of(tag, range);
                self.depth = self.depth.saturating_sub(1);
                if self.depth == 0 && self.outer_shows {
                    let at = self.outer;
                    self.places
                        .extend(self.names.drain(..).map(|name| (name, at)));
                }
            }
            Event::Text(text) | Event::Code(text) => self.shown(&text),
            Event::Html(part) => self.html.push_str(&part),
            Event::InlineHtml(part) => self.inline_html(&part, range),
            Event::FootnoteReference(name) => {
                self.references.push((range, name.into_owned()));
                self.shown("");
                if let Some(link) = &mut self.link {
                    link.is_nested = true;
                }
            }
            Event::SoftBreak | Event::HardBreak => self.said(" "),
            Event::Rule => self.notes_from = None,
            // A box that nobody can press is no box: words say it to everyone.
            Event::TaskListMarker(is_done) => {
                let state = if is_done { "Done" } else { "To do" };
                self.edit((range, format!("**{state}** \u{b7}")));
            }
            _ => {}
        }
    }

    fn start_of(&mut self, tag: Tag<'a>, range: Range<usize>) {
        match tag {
            Tag::Heading { .. } => self.heading = Some(String::new()),
            Tag::Table(_) => self.is_in_table = true,
            Tag::HtmlBlock => self.html.clear(),
            Tag::BlockQuote(Some(kind)) => self.alert = Some((range, title(kind))),
            Tag::FootnoteDefinition(name) => self.footnote(name, &range),
            Tag::Link { dest_url, .. } => match &mut self.link {
                Some(outer) => outer.is_nested = true,
                None => self.open_link(range, dest_url.into_owned()),
            },
            Tag::Image { dest_url, .. } if self.picture.is_none() => {
                self.picture = Some((dest_url.into_owned(), String::new()));
            }
            _ => {}
        }
    }

    fn end_of(&mut self, tag: TagEnd, range: Range<usize>) {
        match tag {
            TagEnd::Heading(_) => {
                if let Some(text) = self.heading.take() {
                    self.name_heading(&text);
                }
                self.end_of_line();
            }
            TagEnd::Paragraph | TagEnd::TableCell | TagEnd::Item => self.end_of_line(),
            TagEnd::Table => self.is_in_table = false,
            TagEnd::HtmlBlock => self.html_block(range),
            TagEnd::Link => {
                if self.link.as_ref().is_some_and(|link| link.range == range)
                    && let Some(link) = self.link.take()
                {
                    self.lift_pictures(&link, range);
                }
            }
            TagEnd::Image => {
                if let Some((source, description)) = self.picture.take() {
                    self.pictured(source, description);
                }
            }
            _ => {}
        }
    }

    /// What is open in a line does not go on in the next one.
    fn end_of_line(&mut self) {
        self.link = None;
        self.elements.clear();
    }

    /// Text that is part of what a heading or a picture is called.
    fn said(&mut self, text: &str) {
        if let Some((_, description)) = &mut self.picture {
            description.push_str(text);
        } else if let Some(heading) = &mut self.heading {
            heading.push_str(text);
        }
    }

    fn shown(&mut self, text: &str) {
        self.said(text);
        self.outer_shows = true;
        if self.picture.is_none()
            && let Some(link) = &mut self.link
        {
            link.has_text |= !text.trim().is_empty();
        }
    }

    fn name_heading(&mut self, text: &str) {
        let name = heading_name(text);
        // The second one of the same name gets a number.
        let count = self.heading_names.entry(name.clone()).or_default();
        self.names.push(if *count == 0 {
            name
        } else {
            format!("{name}-{count}")
        });
        *count += 1;
    }

    fn open_link(&mut self, range: Range<usize>, address: String) {
        self.link = Some(Link {
            range,
            address,
            pictures: Vec::new(),
            has_text: false,
            is_nested: false,
        });
    }

    fn pictured(&mut self, source: String, description: String) {
        self.outer_shows = true;
        match &mut self.link {
            Some(link) => link.pictures.push((source, description)),
            None => {
                self.pictures.add(&source, None);
            }
        }
    }

    /// Writes a link that has nothing but pictures as these pictures, if all of them are there.
    /// They know where they lead.
    fn lift_pictures(&mut self, link: &Link, range: Range<usize>) -> bool {
        let mut are_there = !link.has_text && !link.pictures.is_empty() && !self.is_in_table;
        for (source, _) in &link.pictures {
            are_there &= self.pictures.add(source, Some(&link.address));
        }
        if are_there {
            let written = link
                .pictures
                .iter()
                .map(|(source, text)| picture(source, text));
            self.edit((range, written.collect::<Vec<_>>().join(" ")));
        }
        are_there
    }

    // HTML.

    fn inline_html(&mut self, part: &str, range: Range<usize>) {
        let Some(tag) = html::Tag::only(part) else {
            return;
        };
        if !tag.is_known() {
            // It is the name of something, like that of a file in a command.
            self.edit((range.start..range.start + 1, "&lt;".to_owned()));
            self.shown(part);
            return;
        }
        if tag.is_end {
            self.end_element(&tag.name, range);
            return;
        }
        self.names.extend(tag.anchor().map(str::to_lowercase));
        match tag.name.as_str() {
            "br" => {
                let instead = if self.is_in_table || self.heading.is_some() {
                    " ".to_owned()
                } else if self.ends_line(range.end) {
                    "\\".to_owned()
                } else {
                    format!("\\\n{}", self.margin(range.start))
                };
                self.edit((range, instead));
                self.said(" ");
            }
            "img" => {
                let Some(source) = tag.get("src") else { return };
                let description = tag.get("alt").unwrap_or_default();
                self.edit((range, picture(source, description)));
                self.pictured(source.to_owned(), description.to_owned());
            }
            "a" => {
                let Some(address) = tag.get("href") else {
                    return;
                };
                if self.link.is_none() {
                    self.open_link(range.clone(), address.to_owned());
                    self.elements.push(Element {
                        name: tag.name,
                        range,
                    });
                }
            }
            "b" | "strong" | "i" | "em" | "code" | "kbd" if self.elements.len() < MOST_OPEN => {
                self.elements.push(Element {
                    name: tag.name,
                    range,
                });
            }
            _ => {}
        }
    }

    fn end_element(&mut self, name: &str, range: Range<usize>) {
        let Some(at) = self
            .elements
            .iter()
            .rposition(|element| element.name == name)
        else {
            return;
        };
        let start = self.elements.swap_remove(at).range;
        self.elements.truncate(at);
        let inside = self.text.get(start.end..range.start).unwrap_or_default();
        let mark = match name {
            "a" => {
                if let Some(link) = self.link.take() {
                    self.end_link(&link, inside, range);
                }
                return;
            }
            "code" | "kbd" => "`",
            "b" | "strong" => "**",
            _ => "*",
        };
        let can_be = if mark == "`" {
            !inside.contains(['`', '&', '<', '\\', '\n'])
        } else {
            // Next to anything else the stars could be read as stars.
            inside.starts_with(char::is_alphanumeric) && inside.ends_with(char::is_alphanumeric)
        };
        if can_be && !inside.trim().is_empty() {
            self.edit((start, mark.to_owned()));
            self.edit((range, mark.to_owned()));
        }
    }

    fn end_link(&mut self, link: &Link, inside: &str, end: Range<usize>) {
        if self.lift_pictures(link, link.range.start..end.end) {
            return;
        }
        let count = |bracket: u8| memchr::memchr_iter(bracket, inside.as_bytes()).count();
        let is_empty = !link.has_text && link.pictures.is_empty();
        if link.is_nested || is_empty || count(b'[') != count(b']') {
            return;
        }
        self.edit((link.range.clone(), "[".to_owned()));
        self.edit((end, format!("]({})", target(&link.address))));
    }

    fn html_block(&mut self, range: Range<usize>) {
        let source = std::mem::take(&mut self.html);
        let written = html::to_markdown(&source, &mut self.pictures);
        self.names.extend(written.anchors);
        for heading in &written.headings {
            self.name_heading(heading);
        }
        self.outer_shows |= !written.text.is_empty();
        let margin = self.margin(range.start);
        // An empty line on both sides, for HTML needs none and Markdown does.
        self.blank_before(range.start, &margin);
        let breaks = memchr::memchr_iter(b'\n', written.text.as_bytes()).count();
        if !self.take(breaks.saturating_mul(margin.len())) {
            return;
        }
        let mut written = written.text.replace('\n', &format!("\n{margin}"));
        let text = self.text.get(range.clone()).unwrap_or_default();
        let end = range.start + text.trim_end_matches(['\n', '\r']).len();
        if !self.is_blank_line(self.line_end(end) + 1) {
            written.push('\n');
            written.push_str(margin.trim_end());
        }
        self.edit((range.start..end, written));
    }

    // Footnotes and alerts.

    /// Writes a footnote as an item of a numbered list, which can have several paragraphs as well.
    fn footnote(&mut self, name: Cow<'a, str>, range: &Range<usize>) {
        let label = self
            .text
            .get(range.clone())
            .and_then(|text| text.find("]:"));
        let Some(label) = label else { return };
        let is_first = self.notes_from.is_none();
        if self.depth == 1 {
            let from = *self.notes_from.get_or_insert(self.outer);
            self.outer = from;
        }
        if is_first {
            let margin = self.margin(range.start);
            self.blank_before(range.start, &margin);
        }
        self.footnote_count += 1;
        let number = self.footnote_count;
        self.footnotes.entry(name.into_owned()).or_insert(number);
        self.names.push(format!("footnote-{number}"));
        self.outer_shows = true;
        let end = range.start + label + 2;
        let is_apart = self
            .text
            .as_bytes()
            .get(end)
            .is_none_or(u8::is_ascii_whitespace);
        let space = if is_apart { "" } else { " " };
        self.edit((range.start..end, format!("{number}){space}")));
    }

    /// Writes the mark of an alert as its title, when what comes after it is known.
    fn alert(&mut self, next: &Event<'a>, range: &Range<usize>) {
        let Some((quote, title)) = self.alert.take() else {
            return;
        };
        let Some(text) = self.text.get(quote.clone()) else {
            return;
        };
        let Some((from, to)) = text.find("[!").zip(text.find(']')) else {
            return;
        };
        let mark = quote.start + from..quote.start + to + 1;
        let is_text = matches!(next, Event::Start(Tag::Paragraph));
        // The text is on the next line, without an empty one between them.
        let is_next = is_text && self.line_start(range.start) == self.line_end(mark.end) + 1;
        let end = if is_next { "\\" } else { "" };
        self.edit((mark, format!("**{title}**{end}")));
    }

    // Lines of the document.

    fn line_start(&self, at: usize) -> usize {
        let before = self.text.as_bytes().get(..at).unwrap_or_default();
        memchr::memrchr(b'\n', before).map_or(0, |at| at + 1)
    }

    /// Where the line ends that `at` is in: at its line break, or the end of the text.
    fn line_end(&self, at: usize) -> usize {
        let after = self.text.as_bytes().get(at..).unwrap_or_default();
        memchr::memchr(b'\n', after).map_or(self.text.len(), |length| at + length)
    }

    fn ends_line(&self, at: usize) -> bool {
        self.text
            .get(at..self.line_end(at))
            .is_some_and(|rest| rest.trim().is_empty())
            && self.line_end(at) < self.text.len()
    }

    /// Whether nothing is on the line that begins there, but for the marks of quotes.
    fn is_blank_line(&self, start: usize) -> bool {
        let line = self
            .text
            .get(start..self.line_end(start))
            .unwrap_or_default();
        line.trim_matches(|letter: char| letter == '>' || letter.is_whitespace())
            .is_empty()
    }

    /// What the lines after this place begin with to be in the same quotes and list items.
    fn margin(&self, at: usize) -> String {
        let before = self.text.get(self.line_start(at)..at).unwrap_or_default();
        let marks =
            before.trim_start_matches(|letter: char| letter == '>' || letter.is_whitespace());
        // In the middle of a line only what it begins with counts.
        let is_mark = marks.len() <= 12
            && marks.split_whitespace().all(|word| {
                let number = word.trim_end_matches(['.', ')']);
                matches!(word, "-" | "*" | "+")
                    || number.len() < word.len() && number.bytes().all(|byte| byte.is_ascii_digit())
            });
        let kept = if is_mark {
            before.len()
        } else {
            before.len() - marks.len()
        };
        let kept = before.get(..kept).unwrap_or_default();
        kept.chars()
            .map(|letter| {
                if matches!(letter, '>' | '\t') {
                    letter
                } else {
                    ' '
                }
            })
            .collect()
    }

    /// Sees to an empty line before a block that begins there.
    fn blank_before(&mut self, at: usize, margin: &str) {
        let start = self.line_start(at);
        let own = self.text.get(start..at).unwrap_or_default();
        let is_alone = own
            .chars()
            .all(|letter| letter == '>' || letter.is_whitespace());
        if start > 0 && is_alone && !self.is_blank_line(self.line_start(start - 1)) {
            self.edit((start..start, format!("{}\n", margin.trim_end())));
        }
    }
}

fn title(kind: BlockQuoteKind) -> &'static str {
    match kind {
        BlockQuoteKind::Note => "Note",
        BlockQuoteKind::Tip => "Tip",
        BlockQuoteKind::Important => "Important",
        BlockQuoteKind::Warning => "Warning",
        BlockQuoteKind::Caution => "Caution",
    }
}

fn raised(number: usize) -> String {
    let digits = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    let raise = |digit: char| digits.get(digit.to_digit(10)? as usize).copied();
    number.to_string().chars().filter_map(raise).collect()
}
