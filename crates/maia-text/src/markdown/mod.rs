//! Makes a document ready for a renderer that knows the plain forms of Markdown: tables, tasks,
//! code and formulas, but no HTML, no pictures within links, no footnotes and no alerts.
//!
//! What it does not know is written in the forms that it does. So the text that is drawn, found
//! in and copied from is always the same one. A document that this would make many times as long
//! is left as it is written.

mod address;
mod html;
mod pictures;
mod walk;

#[cfg(test)]
mod tests;

use std::cmp::Reverse;
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

pub use address::Destination;
pub use pictures::Picture;

use pictures::Pictures;
use walk::{Done, Walk};

/// Bytes of a document that are laid out. A longer one is read as text.
pub const MOST_BYTES: usize = 512 << 10;

/// A document that is ready to be laid out.
#[derive(Clone, Debug, Default)]
pub struct Page {
    /// The Markdown of it.
    pub text: String,
    /// The pictures that are files here, by the address that the text has for them.
    pub pictures: HashMap<String, Picture>,
    /// The end is missing, for the document is longer than [`MOST_BYTES`].
    pub is_cut: bool,
    /// The names of places, and where in `text` the block with each of them begins.
    anchors: Vec<(String, usize)>,
}

impl Page {
    /// Makes a document ready. Its pictures are looked for in `folder`, so this is for a worker.
    pub fn read(text: &str, folder: Option<&Path>) -> Self {
        let (text, is_cut) = whole_lines(text);
        let mut edits = Vec::new();
        let start = front_matter(text, &mut edits);
        let mut walk = Walk::new(text, start, edits, Pictures::new(folder));
        walk.run();
        let Some(done) = walk.finish() else {
            return Self {
                text: text.to_owned(),
                is_cut,
                ..Self::default()
            };
        };
        let Done {
            edits,
            places,
            pictures,
        } = done;
        let edits = in_order(edits);
        let moves = moves(&edits);
        let anchors = places
            .into_iter()
            .map(|(name, at)| (name, moved(at, &moves)))
            .collect();
        Self {
            text: apply(text, &edits),
            pictures,
            is_cut,
            anchors,
        }
    }

    /// Where in the text the block begins that a link within the document leads to. It is the
    /// start of a line, and of a block that is in no other one.
    pub fn place_of(&self, anchor: &str) -> Option<usize> {
        self.anchors
            .iter()
            .find(|(name, _)| name == anchor)
            .map(|(_, at)| *at)
    }

    /// Where the blocks with names begin.
    pub fn places(&self) -> impl Iterator<Item = usize> {
        self.anchors.iter().map(|(_, at)| *at)
    }
}

fn whole_lines(text: &str) -> (&str, bool) {
    if text.len() <= MOST_BYTES {
        return (text, false);
    }
    let start = text
        .get(..text.floor_char_boundary(MOST_BYTES))
        .unwrap_or_default();
    let end = memchr::memrchr(b'\n', start.as_bytes()).map_or(start.len(), |at| at + 1);
    (start.get(..end).unwrap_or_default(), true)
}

/// Bytes of the document, and what stands there instead.
type Edit = (Range<usize>, String);

/// Puts the edits in the order of the text. Of two that overlap the outer one stays.
fn in_order(mut edits: Vec<Edit>) -> Vec<Edit> {
    edits.sort_by_key(|(range, _)| (range.start, !range.is_empty(), Reverse(range.end)));
    let mut end = 0;
    edits.retain(|(range, _)| {
        let is_free = range.start >= end;
        end = end.max(range.end);
        is_free
    });
    edits
}

fn apply(text: &str, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(text.len() + 256);
    let mut from = 0;
    for (range, instead) in edits {
        out.push_str(text.get(from..range.start).unwrap_or_default());
        out.push_str(instead);
        from = range.end;
    }
    out.push_str(text.get(from..).unwrap_or_default());
    out
}

/// Where each edit ends, before and after all of them.
fn moves(edits: &[Edit]) -> Vec<(usize, usize)> {
    let (mut gone, mut new) = (0, 0);
    let after = edits.iter().map(|(range, instead)| {
        gone += range.len();
        new += instead.len();
        (range.end, range.end + new - gone)
    });
    after.collect()
}

/// Where a place of the document is after the edits. A document can have a name on every line.
fn moved(at: usize, moves: &[(usize, usize)]) -> usize {
    let before = moves.partition_point(|(end, _)| *end <= at);
    let last = before.checked_sub(1).and_then(|last| moves.get(last));
    last.map_or(at, |(end, after)| at - end + after)
}

/// Shows the data at the head of a document as code, and says where the document proper begins.
fn front_matter(text: &str, edits: &mut Vec<Edit>) -> usize {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next().unwrap_or_default();
    let (language, between) = match first.trim_end() {
        "---" => ("yaml", ':'),
        "+++" => ("toml", '='),
        _ => return 0,
    };
    let start = first.len();
    let mut end = start;
    for line in lines {
        let is_end = line.trim_end() == first.trim_end();
        if is_end || (line.trim_end() == "..." && language == "yaml") {
            let data = text.get(start..end).unwrap_or_default();
            let after = end + line.len();
            // Else it is a rule, a text and another rule.
            let mut known = data
                .lines()
                .filter(|line| !line.trim().is_empty() && !line.starts_with('#'));
            if !known.next().is_some_and(|line| line.contains(between)) {
                return 0;
            }
            let fence = "`".repeat(html::backticks(data).max(2) + 1);
            edits.push((0..start, format!("{fence}{language}\n")));
            edits.push((end..after, format!("{fence}\n\n")));
            return after;
        }
        end += line.len();
    }
    0
}
