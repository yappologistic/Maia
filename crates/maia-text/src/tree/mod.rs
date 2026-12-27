//! JSON, JSON Lines, TOML and YAML as a tree that can be folded.
//!
//! The whole tree is one list of small nodes in the order of the file, over one text that holds
//! every key and value once. What a row says is only put together when it is shown.

mod build;
mod json;
mod scan;
#[cfg(test)]
mod tests;
mod toml;
mod yaml;

use std::fmt;
use std::ops::Range;

use maia_base::say;

use crate::select::{Place, Selection};

/// Values kept of one file. Nobody scrolls through more, and it bounds the memory: about 40 bytes
/// for each, next to its text.
pub const MOST_VALUES: usize = 200_000;
/// Maps and lists inside each other. Files that nest deeper were made to do harm.
const MOST_DEPTH: usize = 512;
/// A tree of up to this many values is shown whole at first, a larger one only at its top.
const OPEN_WHOLE: usize = 400;
/// Characters shown of a long text. Copying takes all of it.
const SHOWN: usize = 400;
/// Rows that Page Up and Page Down go.
const PAGE: isize = 20;

/// The ways of writing data that are read here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// JSON, with comments and trailing commas.
    Json,
    /// One JSON value on each line.
    JsonLines,
    /// TOML 1.0.
    Toml,
    /// YAML 1.2.
    Yaml,
}

impl Format {
    /// Its name, for messages.
    pub fn name(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::JsonLines => "JSON Lines",
            Self::Toml => "TOML",
            Self::Yaml => "YAML",
        }
    }

    /// Reads a text. For a worker: a few megabytes take a moment.
    pub fn read(self, text: &str) -> Result<Tree, Wrong> {
        match self {
            Self::Json => json::json(text),
            Self::JsonLines => json::json_lines(text),
            Self::Toml => toml::toml(text),
            Self::Yaml => yaml::yaml(text),
        }
    }
}

/// Why a text is not what its name says. Displayed as "Expected ':' on line 3".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    /// What was found or missing.
    pub what: String,
    /// Where, counted from 1.
    pub line: usize,
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} on line {}", self.what, self.line)
    }
}

/// What a value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Values under keys.
    Map,
    /// Values one after the other.
    List,
    /// A text.
    Text,
    /// A number, kept as it is written: one of 20 digits stays exact.
    Number,
    /// `true` or `false`.
    Boolean,
    /// No value.
    Null,
    /// A date, a time or both.
    Date,
}

impl Kind {
    /// Whether it has values in it.
    pub fn holds(self) -> bool {
        matches!(self, Self::Map | Self::List)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Name {
    /// Where its key is in the text of the tree.
    Key(Range<u32>),
    /// Its number in a list.
    Item(u32),
    /// It is all there is.
    Whole,
}

#[derive(Clone, Debug)]
struct Node {
    name: Name,
    kind: Kind,
    value: Range<u32>,
    depth: u16,
    parent: Option<u32>,
    /// One past the last node inside it.
    end: u32,
    children: u32,
}

/// A file's values. Nodes are numbered in the order of the file.
#[derive(Debug)]
pub struct Tree {
    text: String,
    nodes: Vec<Node>,
    is_open: Vec<bool>,
    /// The nodes shown: those in nothing that is folded.
    rows: Vec<u32>,
    is_cut: bool,
}

/// Where the arrow keys go from a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// To the row above.
    Up,
    /// To the row below.
    Down,
    /// Several rows up.
    PageUp,
    /// Several rows down.
    PageDown,
    /// To the first row.
    First,
    /// To the last row.
    Last,
    /// Folds it, and if there is nothing to fold goes to what it is in.
    Out,
    /// Unfolds it, and if it is unfolded goes into it.
    In,
}

/// What a piece of a row is, for its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The key or the number, and the marks around it.
    Key,
    /// How much is in a folded map or list.
    Count,
    /// The value.
    Value(Kind),
}

/// A row as it is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// All of its text.
    pub text: String,
    /// Its pieces, one after the other, without gaps.
    pub parts: Vec<(Range<usize>, Part)>,
    /// How far in it stands: 0 at the top.
    pub depth: u16,
    /// Folded or not, for one with something in it.
    pub is_open: Option<bool>,
}

impl Row {
    fn add(&mut self, text: &str, part: Part) {
        let start = self.text.len();
        self.text.push_str(text);
        self.parts.push((start..self.text.len(), part));
    }

    /// The value of a row that has one.
    pub fn value(&self) -> Option<&str> {
        let is_value = |part: &&(_, Part)| matches!(part.1, Part::Value(_));
        let (bytes, _) = self.parts.iter().find(is_value)?;
        self.text.get(bytes.clone())
    }
}

impl Tree {
    fn new(text: String, nodes: Vec<Node>, is_cut: bool) -> Self {
        let is_small = nodes.len() <= OPEN_WHOLE;
        let is_open = nodes
            .iter()
            .map(|node| is_small || node.depth == 0)
            .collect();
        let mut tree = Self {
            text,
            nodes,
            is_open,
            rows: Vec::new(),
            is_cut,
        };
        tree.lay_out();
        tree
    }

    fn lay_out(&mut self) {
        self.rows.clear();
        let mut next = 0;
        while let Some(node) = self.nodes.get(next as usize) {
            self.rows.push(next);
            let is_folded = node.kind.holds() && !self.is_open(next);
            next = if is_folded { node.end } else { next + 1 };
        }
    }

    fn node(&self, node: u32) -> Option<&Node> {
        self.nodes.get(node as usize)
    }

    fn is_open(&self, node: u32) -> bool {
        self.is_open.get(node as usize).copied().unwrap_or(true)
    }

    fn kept(&self, range: &Range<u32>) -> &str {
        let range = range.start as usize..range.end as usize;
        self.text.get(range).unwrap_or_default()
    }

    /// What to say of a tree that is not all of its file.
    pub fn note(&self) -> Option<String> {
        let count = say::number(self.nodes.len() as u64);
        self.is_cut.then(|| format!("First {count} values"))
    }

    /// The nodes shown, from top to bottom.
    pub fn rows(&self) -> &[u32] {
        &self.rows
    }

    /// The row where a shown node is.
    pub fn row_of(&self, node: u32) -> Option<usize> {
        self.rows.binary_search(&node).ok()
    }

    /// Whether a node has something in it and can be folded.
    pub fn has_children(&self, node: u32) -> bool {
        self.node(node).is_some_and(|node| node.children > 0)
    }

    /// Folds a node, or unfolds it.
    pub fn toggle(&mut self, node: u32) {
        if self.has_children(node)
            && let Some(is_open) = self.is_open.get_mut(node as usize)
        {
            *is_open = !*is_open;
            self.lay_out();
        }
    }

    /// Does what an arrow key does with `node` picked. Gives the node that is picked then.
    pub fn step(&mut self, node: u32, step: Step) -> u32 {
        let row = self.row_of(node).unwrap_or(0);
        let last = self.rows.len().saturating_sub(1);
        let go = |rows: isize| {
            let row = row.saturating_add_signed(rows).min(last);
            self.rows.get(row).copied().unwrap_or(0)
        };
        match step {
            Step::Up => go(-1),
            Step::Down => go(1),
            Step::PageUp => go(-PAGE),
            Step::PageDown => go(PAGE),
            Step::First => go(isize::MIN),
            Step::Last => go(isize::MAX),
            Step::In if !self.has_children(node) => node,
            Step::In if self.is_open(node) => node + 1,
            Step::Out if !self.has_children(node) || !self.is_open(node) => {
                let parent = self.node(node).and_then(|node| node.parent);
                parent.unwrap_or(node)
            }
            Step::In | Step::Out => {
                self.toggle(node);
                node
            }
        }
    }

    /// Where a value is, as `jq` and most languages write it: `.a.b[0]["odd key"]`.
    pub fn path(&self, node: u32) -> String {
        let mut parts = Vec::new();
        let mut next = Some(node);
        while let Some(node) = next.and_then(|node| self.node(node)) {
            parts.push(match &node.name {
                Name::Whole => ".".to_owned(),
                Name::Item(index) => format!("[{index}]"),
                Name::Key(key) => match self.kept(key) {
                    key if is_word(key) => format!(".{key}"),
                    key => format!("[{}]", quoted(key, usize::MAX)),
                },
            });
            next = node.parent;
        }
        parts.reverse();
        parts.concat()
    }

    /// What a node's row says.
    pub fn row(&self, node: u32) -> Row {
        let Some(about) = self.node(node) else {
            return Row::default();
        };
        let holds = about.kind.holds();
        let mut row = Row {
            depth: about.depth,
            is_open: (about.children > 0).then(|| self.is_open(node)),
            ..Row::default()
        };
        let name = match &about.name {
            Name::Whole => None,
            Name::Item(index) => Some(index.to_string()),
            Name::Key(key) => match self.kept(key) {
                key if key.is_empty() || key.contains([' ', ':', '"', '\n', '\t', '\r']) => {
                    Some(quoted(key, SHOWN))
                }
                key => Some(start_of(key).into_owned()),
            },
        };
        if let Some(name) = name {
            row.add(&(name + if holds { "" } else { ": " }), Part::Key);
        }
        let (open, close) = if about.kind == Kind::Map {
            ('{', '}')
        } else {
            ('[', ']')
        };
        match about.kind {
            Kind::Map | Kind::List if about.children == 0 => {
                row.add(&format!("  {open}{close}"), Part::Key);
            }
            Kind::Map | Kind::List if row.is_open == Some(true) => {}
            Kind::Map | Kind::List => {
                row.add(&format!("  {open}…{close} "), Part::Key);
                let (one, many) = match about.kind {
                    Kind::Map => ("key", "keys"),
                    _ => ("item", "items"),
                };
                let count = say::count(about.children as usize, one, many);
                row.add(&count, Part::Count);
            }
            Kind::Text => {
                let text = quoted(self.kept(&about.value), SHOWN);
                row.add(&text, Part::Value(Kind::Text));
            }
            kind => row.add(&start_of(self.kept(&about.value)), Part::Value(kind)),
        }
        row
    }

    /// What copying a node takes: a value as it is, of a map or list the rows shown of it.
    pub fn text_of(&self, node: u32) -> String {
        match self.node(node) {
            None => String::new(),
            Some(about) if about.kind.holds() => {
                let last = about.end.saturating_sub(1) as usize;
                let end = Place::new(last, usize::MAX);
                self.selected(&Selection::new(Place::new(node as usize, 0), end))
            }
            Some(about) => self.kept(&about.value).to_owned(),
        }
    }

    /// The selected text, as it is shown. The lines of its places are nodes, not rows, so that a
    /// selection stays where it is when something above it is folded.
    pub fn selected(&self, selection: &Selection) -> String {
        let (first, last) = selection.ends();
        let start = self
            .rows
            .partition_point(|&row| (row as usize) < first.line);
        let rows = self.rows.get(start..).unwrap_or_default();
        let base = rows.first().and_then(|&row| self.node(row));
        let base = base.map_or(0, |node| node.depth);
        let mut out = String::new();
        for &node in rows.iter().take_while(|&&row| row as usize <= last.line) {
            let row = self.row(node);
            if !out.is_empty() {
                out.push('\n');
                let depth = usize::from(row.depth.saturating_sub(base));
                out.extend(std::iter::repeat_n("  ", depth));
            }
            if let Some(part) = selection.on_line(node as usize, row.text.len()) {
                out.push_str(row.text.get(part.bytes).unwrap_or_default());
            }
        }
        out
    }
}

/// A key that needs no quotes in a path.
fn is_word(key: &str) -> bool {
    let is_part = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
    key.bytes().all(is_part) && key.starts_with(|first: char| !first.is_ascii_digit())
}

/// `text` in quotes on one line, at most `most` characters of it.
fn quoted(text: &str, most: usize) -> String {
    let end = text
        .char_indices()
        .nth(most)
        .map_or(text.len(), |(end, _)| end);
    let mut out = String::with_capacity(end + 2);
    out.push('"');
    for character in text.chars().take(most) {
        match character {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '"' => out.push_str("\\\""),
            _ => out.push(character),
        }
    }
    if end < text.len() {
        out.push('…');
    }
    out.push('"');
    out
}

/// The start of a word that may be endless.
fn start_of(word: &str) -> std::borrow::Cow<'_, str> {
    match word.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}…", word.get(..end).unwrap_or_default()).into(),
        None => word.into(),
    }
}
