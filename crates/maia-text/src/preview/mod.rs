//! What a file that may be text is shown as.

#[cfg(test)]
mod tests;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use maia_base::Wake;
use maia_base::files::open_plain;

use crate::diff::Diff;
use crate::encoding::Written;
use crate::environment::Environment;
use crate::follow::Known;
use crate::language::language_for;
use crate::large::{LargeFile, View};
use crate::lines::Lines;
use crate::markdown::Page;
use crate::stamp::Stamp;
use crate::table::Table;
use crate::tree::{Format, Tree};

/// A longer text is not read whole, but where it is looked at.
const LARGEST_TEXT: u64 = 1 << 20;
/// The same for what is taken apart: data and tables.
const LARGEST_DATA: u64 = 8 << 20;
/// Bytes looked at to tell what a file is.
const LOOK: u64 = 8 << 10;

/// What a text is, by the name of its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Nothing more than that.
    Plain,
    /// Text with headings, links and the like.
    Markdown,
    /// Data in one of the formats that are shown as a tree.
    Data(Format),
    /// Delimited text.
    Table,
    /// Secrets, a line each.
    Environment,
    /// A log, whose newest lines matter most: it is offered to be followed and filtered.
    Log,
    /// A diff or patch.
    Diff,
}

impl Kind {
    /// The kind of a file with this name.
    pub fn of(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        if crate::environment::is_environment_file(&name) {
            return Self::Environment;
        }
        if crate::diff::is_diff(&name) {
            return Self::Diff;
        }
        let format = match name.as_str() {
            "cargo.lock" | "pdm.lock" | "pipfile" | "poetry.lock" | "uv.lock" => Format::Toml,
            "composer.lock" | "deno.lock" | "flake.lock" | "pipfile.lock" => Format::Json,
            _ => match name.rsplit_once('.').map_or("", |(_, extension)| extension) {
                "md" | "markdown" | "mdown" | "mkd" | "mkdn" => return Self::Markdown,
                "csv" | "tsv" | "tab" | "psv" => return Self::Table,
                "log" => return Self::Log,
                "json" | "jsonc" | "geojson" | "webmanifest" => Format::Json,
                "jsonl" | "ndjson" => Format::JsonLines,
                "toml" => Format::Toml,
                "yaml" | "yml" => Format::Yaml,
                _ => return Self::Plain,
            },
        };
        Self::Data(format)
    }

    fn largest(self) -> u64 {
        match self {
            Self::Plain | Self::Markdown | Self::Log => LARGEST_TEXT,
            Self::Data(_) | Self::Table | Self::Environment | Self::Diff => LARGEST_DATA,
        }
    }
}

/// A file as it can be shown.
pub struct Preview {
    /// Its text or its bytes.
    pub body: Body,
    /// What else can be made of its text.
    pub shape: Option<Shape>,
    /// Why there is no shape, though its name says that there should be one.
    pub note: Option<String>,
    /// The language it is in, for the highlighter.
    pub language: Option<&'static str>,
}

/// The plain content of a file.
pub enum Body {
    /// All of its text, or the end of a log.
    Text(Text),
    /// A file that is too large to be read whole, or no text.
    Large(LargeFile),
}

/// A text that is in memory.
pub struct Text {
    /// Its lines.
    pub lines: Lines,
    /// How the file has it.
    pub written: Written,
    /// Up to where the file was read: from there on it can be followed.
    pub known: Known,
    /// Only the end of the file is there.
    pub is_end: bool,
}

/// A text that was taken apart.
pub enum Shape {
    /// Markdown, ready to be laid out.
    Markdown(Page),
    /// Data, as a tree.
    Tree(Tree),
    /// Rows and columns.
    Table(Table),
    /// Keys, and hidden values.
    Environment(Environment),
    /// Changes of files.
    Diff(Diff),
}

/// Reads a file for its preview, by its name and what is in it. `None` when it is no file, cannot
/// be read, or has secrets that could not be hidden. For a worker.
pub fn read(path: &Path, wake: Wake) -> Option<Preview> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let kind = Kind::of(&name);
    let mut file = open_plain(path)?;
    let stamp = Stamp::of(&file).ok()?;
    let start = read_part(&mut file, 0, LOOK)?;
    let Some(written) = Written::of(&start) else {
        return if kind == Kind::Environment {
            None
        } else {
            large(path, View::Bytes, wake)
        };
    };
    let first_line = written
        .encoding
        .read(start.strip_prefix(written.mark()).unwrap_or(&start));
    let language = language_for(&name, first_line.lines().next().unwrap_or_default());
    // One that grows meanwhile is as long as it was.
    let size = stamp.size();
    let is_whole = size <= kind.largest();
    if !is_whole && kind != Kind::Log {
        if kind == Kind::Environment {
            return None;
        }
        let mut preview = large(path, View::Lines(written.encoding), wake)?;
        preview.language = language;
        (preview.shape, preview.note) = shape_of_start(&mut file, kind, written, &name);
        return Some(preview);
    }
    let from = if is_whole { 0 } else { end_part(size, written) };
    let bytes = read_part(&mut file, from, size - from)?;
    let end = from + bytes.len() as u64;
    let text = text_of(&bytes, from, written);
    let (shape, note) = shape(kind, &text, &name, path.parent());
    let lines = Lines::new(text);
    let shape = match kind {
        Kind::Environment => Some(Shape::Environment(Environment::new(&lines))),
        _ => shape,
    };
    Some(Preview {
        body: Body::Text(Text {
            lines,
            written,
            known: Known { stamp, end },
            is_end: !is_whole,
        }),
        shape,
        note,
        language,
    })
}

fn large(path: &Path, view: View, wake: Wake) -> Option<Preview> {
    Some(Preview {
        body: Body::Large(LargeFile::open(path, view, wake)?),
        shape: None,
        note: None,
        language: None,
    })
}

fn read_part(file: &mut File, from: u64, length: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(from)).ok()?;
    file.take(length).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// Where the last megabyte of a log begins.
fn end_part(size: u64, written: Written) -> u64 {
    (size - LARGEST_TEXT).next_multiple_of(written.encoding.unit() as u64)
}

/// The text of some bytes, without the mark at the start of the file, or the part of a line where
/// it does not begin there.
fn text_of(bytes: &[u8], from: u64, written: Written) -> String {
    let bytes = if from == 0 {
        bytes.strip_prefix(written.mark()).unwrap_or(bytes)
    } else {
        let end = written.encoding.line_ends(bytes).next();
        bytes.get(end.unwrap_or(0)..).unwrap_or_default()
    };
    written.encoding.read(bytes).into_owned()
}

/// Takes a text apart, and says why when that cannot be done.
fn shape(
    kind: Kind,
    text: &str,
    name: &str,
    folder: Option<&Path>,
) -> (Option<Shape>, Option<String>) {
    match kind {
        Kind::Plain | Kind::Log | Kind::Environment => (None, None),
        Kind::Markdown => (Some(Shape::Markdown(Page::read(text, folder))), None),
        Kind::Table => (
            Some(Shape::Table(Table::read(text.to_owned(), name, false))),
            None,
        ),
        Kind::Diff => (Some(Shape::Diff(Diff::read(text))), None),
        Kind::Data(format) => match format.read(text) {
            Ok(tree) => (Some(Shape::Tree(tree)), None),
            Err(wrong) => (
                None,
                Some(format!("Can’t read this as {}: {wrong}", format.name())),
            ),
        },
    }
}

/// The same for a file that is too large for that: what is made of lines is made of the first of
/// them. The rest would be wrong if it were cut.
fn shape_of_start(
    file: &mut File,
    kind: Kind,
    written: Written,
    name: &str,
) -> (Option<Shape>, Option<String>) {
    let mut start = || {
        let bytes = read_part(file, 0, LARGEST_DATA)?;
        let mut text = text_of(&bytes, 0, written);
        text.truncate(memchr::memrchr(b'\n', text.as_bytes()).map_or(0, |at| at + 1));
        Some(text)
    };
    match kind {
        Kind::Data(Format::JsonLines) => match start().map(|text| Format::JsonLines.read(&text)) {
            Some(Ok(tree)) => (Some(Shape::Tree(tree)), Some("The first 8 MB".to_owned())),
            _ => (None, None),
        },
        Kind::Table => {
            let table = start().map(|text| Table::read(text, name, true));
            (table.map(Shape::Table), None)
        }
        Kind::Diff => (start().map(|text| Shape::Diff(Diff::read(&text))), None),
        Kind::Data(format) => (
            None,
            Some(format!("Over 8 MB: shown as {} text", format.name())),
        ),
        _ => (None, None),
    }
}
