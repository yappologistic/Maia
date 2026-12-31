//! What is written in an office document, for where nothing draws its pages.
//!
//! These documents are archives of XML. What comes out is as a book is: one Markdown text, with
//! headings, lists and tables, without pictures and colours. A stranger made the file, so there is
//! an end to what is read of it and to what is shown.

mod microsoft;
mod number;
mod open;
#[cfg(test)]
mod tests;
mod writer;

use std::cell::Cell;
use std::path::Path;
use std::time::{Duration, Instant};

use maia_base::can;
use maia_base::work::Cancel;

use super::xml::{self, Piece};
use super::{Book, ReadMember, epub};

/// The largest part of a document that is read. A sheet with a million cells is about as large.
const LARGEST_PART: usize = 48 << 20;
/// The most that is read of one document in all. A small file can say of itself that it is huge.
const MOST_READ: usize = 160 << 20;
/// What a part counts for that could not be read. It may have been unpacked up to where it was too
/// much.
const FAILED: usize = 8 << 20;
/// A real document is read in much less.
const PATIENCE: Duration = Duration::from_secs(10);
/// Sheets and slides read at most.
const MOST_PARTS: usize = 1000;

/// Which of the documents it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Word,
    Excel,
    PowerPoint,
    /// All of the Open Document formats: they are written alike.
    Open,
}

impl Kind {
    fn of(extension: &str) -> Option<Self> {
        Some(match extension.to_ascii_lowercase().as_str() {
            "docx" => Self::Word,
            "xlsx" => Self::Excel,
            "pptx" => Self::PowerPoint,
            "odt" | "ods" | "odp" => Self::Open,
            _ => return None,
        })
    }
}

/// What there is to say of a document that cannot be shown, because its format is an older one.
pub(crate) fn missing(extension: &str) -> Option<&'static str> {
    let is_old = ["doc", "xls", "ppt"]
        .iter()
        .any(|old| extension.eq_ignore_ascii_case(old));
    is_old.then_some(if can::CONFINE {
        "Showing older Office documents needs LibreOffice and Poppler"
    } else {
        "Older Office documents are shown once they are saved in a newer format"
    })
}

/// Whether the extension is one of a document whose words can be read here. The older formats
/// are no archives, and are not.
pub(crate) fn has_words(extension: &str) -> bool {
    Kind::of(extension).is_some()
}

/// The words of the document with this extension, or why they cannot be shown.
pub(crate) fn read_words(
    read: ReadMember<'_>,
    extension: &str,
    cancel: &Cancel,
) -> Result<Book, String> {
    read_within(read, extension, cancel, PATIENCE)
}

/// The same, with as much time as `patience` for all but the reading of the file.
fn read_within(
    read: ReadMember<'_>,
    extension: &str,
    cancel: &Cancel,
    patience: Duration,
) -> Result<Book, String> {
    const REFUSED: &str = "Can't preview this document";
    let left = Cell::new(MOST_READ);
    let waited = Cell::new(Duration::ZERO);
    let part = |path: &Path| {
        let most = left.get().min(LARGEST_PART);
        if cancel.is_cancelled() || most == 0 {
            return Err(REFUSED.to_owned());
        }
        let asked = Instant::now();
        let bytes = read(path, most);
        waited.set(waited.get() + asked.elapsed());
        let taken = bytes.as_ref().map_or(FAILED, Vec::len);
        left.set(left.get().saturating_sub(taken));
        let bytes = bytes?;
        Ok::<_, String>(String::from_utf8_lossy(&bytes).into_owned())
    };
    let document = Reading {
        part: &part,
        cancel,
        began: Instant::now(),
        waited: &waited,
        patience,
        is_cut: Cell::new(false),
    };
    let text = match Kind::of(extension).ok_or(REFUSED)? {
        Kind::Word => microsoft::word(&document),
        Kind::Excel => microsoft::excel(&document),
        Kind::PowerPoint => microsoft::power_point(&document),
        Kind::Open => {
            part(Path::new("content.xml")).map(|content| open::content(&document, &content))
        }
    };
    // What the reader of archives says is about archives, which nobody opened here.
    let mut text = text.map_err(|_| REFUSED)?;
    let is_cut = document.is_cut.get();
    if text.trim().is_empty() {
        if is_cut {
            return Err("This document is too large to be shown".to_owned());
        }
        return Err("There are no words in this document".to_owned());
    }
    if is_cut || text.len() > epub::MOST_TEXT {
        epub::cut(&mut text, "document");
    }
    Ok(Book {
        text,
        ..Book::default()
    })
}

/// A document that is being read.
struct Reading<'a> {
    part: &'a dyn Fn(&Path) -> Result<String, String>,
    cancel: &'a Cancel,
    began: Instant,
    /// How much of the time since then went by until the parts were there. A slow drive is not the
    /// fault of the document.
    waited: &'a Cell<Duration>,
    /// Reading ends after this much time besides, with what there is by then.
    patience: Duration,
    /// Whether it did.
    is_cut: Cell<bool>,
}

impl Reading<'_> {
    /// One part of it as text.
    fn part(&self, path: &Path) -> Result<String, String> {
        (self.part)(path)
    }

    /// The pieces of the part `text`. They end early when nobody wants them any longer or the
    /// document has taken too long, whatever it is that is slow about it.
    fn pieces<'t>(&self, text: &'t str) -> impl Iterator<Item = Piece<'t>> {
        let mut read = 0_usize;
        xml::pieces(text).take_while(move |_| {
            read += 1;
            if !read.is_multiple_of(256) {
                return true;
            }
            let worked = self.began.elapsed().saturating_sub(self.waited.get());
            if worked >= self.patience {
                self.is_cut.set(true);
            }
            !self.is_cut.get() && !self.cancel.is_cancelled()
        })
    }
}
