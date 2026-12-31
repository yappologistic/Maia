//! What is shown of one file next to a list: its picture, its pages, its film.
//!
//! [`Preview::open`] finds out what a file is by its name and begins to read it. Everything it
//! takes runs on other threads and is ended when the preview is dropped, because another file
//! was chosen.

mod later;
mod pages;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::names::extension_at;
use maia_base::tool::Tools;
use maia_base::{Wake, can};

pub use later::{Answer, Later};
pub use pages::{Document, Page, Pages, Shown, page_side};

use crate::books::{self, Archive, Book, office as words};
use crate::font::{self, Sheet};
use crate::media::{self, Pdf, Player, Probe};
use crate::{office, photo_tools};

/// Films are played no wider than this, in pixels, and no narrower.
const FILM_WIDTHS: [u32; 2] = [320, 1280];
/// How large the cover of a book is made.
const COVER_SIDE: u32 = 512;

/// What previews are made with.
#[derive(Clone, Debug)]
pub struct Means {
    /// The programs of the system.
    pub tools: Tools,
    /// The folder for converted office documents.
    pub documents: PathBuf,
    /// The person's folder of fonts, to say whether one is installed.
    pub fonts: Option<PathBuf>,
    /// Reads archives. None when there is nothing to read them with.
    pub archive: Option<Arc<dyn Archive>>,
}

/// A file to be shown.
#[derive(Clone, Copy, Debug)]
pub struct Subject<'a> {
    /// Where it is. It is a plain file, not a folder or a device.
    pub path: &'a Path,
    /// Its type, such as `video/mp4`.
    pub mime: &'a str,
    /// Whether there are thumbnails of files like it.
    pub has_thumbnail: bool,
}

/// What is shown of a file.
#[derive(Debug)]
pub enum Preview {
    /// Its thumbnail, as large as the place for it. It may also move, see
    /// [`crate::animation`].
    Picture,
    /// A document or a comic, page by page.
    Pages(Pages),
    /// The text of a book or of an office document, or why it cannot be read.
    Book(Later<Result<Book, String>>),
    /// A font's names and samples, or why it cannot be read.
    Font(Later<Result<Sheet, String>>),
    /// Film or music.
    Media(Box<Media>),
    /// Why nothing is shown, and what would help.
    Note(&'static str),
}

impl Preview {
    /// Begins the preview of a file. None for one that is no matter for pictures: text, an
    /// archive, a database. `scale` is how many pixels a point has.
    pub fn open(subject: Subject<'_>, means: &Means, scale: f32, wake: Wake) -> Option<Self> {
        let path = subject.path.to_owned();
        let name = subject.path.file_name()?.as_encoded_bytes();
        let end = name.get(extension_at(name)..).map(str::from_utf8);
        let end = end.and_then(Result::ok).unwrap_or_default();
        let tools = &means.tools.for_strangers();
        let archive = means.archive.clone();
        if let Some(archive) = archive.filter(|_| books::is_book(end) || books::is_comic(end)) {
            if books::is_comic(end) {
                let comic = Document::Comic(path, archive);
                return Some(Self::Pages(Pages::new(comic, tools, wake)));
            }
            return Some(Self::Book(Later::new(wake, move |cancel| {
                let read = |member: &Path, most| archive.read(&path, member, most);
                books::read_book(&read, COVER_SIDE, cancel)
            })));
        }
        let archive = means.archive.clone();
        if font::is_font(end) {
            let fonts = means.fonts.clone();
            let read = move |_: &_| font::read(&path, scale, fonts.as_deref());
            return Some(Self::Font(Later::new(wake, read)));
        }
        let draws_pages = Pdf::can(tools);
        if draws_pages && (end.eq_ignore_ascii_case("pdf") || subject.mime == "application/pdf") {
            return Some(Self::Pages(Pages::new(Document::Pdf(path), tools, wake)));
        }
        // Before thumbnails: one of these shows the first page, and here are all of them.
        if draws_pages && office::is_office(end) && office::can_convert(tools) {
            let document = Document::Office(path, means.documents.clone());
            return Some(Self::Pages(Pages::new(document, tools, wake)));
        }
        // One small picture of the first page says less than all the words, but for a system that
        // draws the page as it is.
        let has_picture = subject.has_thumbnail && can::DRAWS_DOCUMENTS;
        if let Some(archive) = archive.filter(|_| words::has_words(end) && !has_picture) {
            let end = end.to_owned();
            return Some(Self::Book(Later::new(wake, move |cancel| {
                let read = |member: &Path, most| archive.read(&path, member, most);
                words::read_words(&read, &end, cancel)
            })));
        }
        let plays = ["video/", "audio/"]
            .iter()
            .any(|kind| subject.mime.starts_with(kind));
        if plays && tools.have("ffprobe") {
            return Some(Self::Media(Box::new(Media::new(&path, tools, wake))));
        }
        if subject.has_thumbnail {
            return Some(Self::Picture);
        }
        let missing = photo_tools::missing(end).or_else(|| words::missing(end));
        missing.map(Self::Note)
    }
}

/// A film or music that can be played.
#[derive(Debug)]
pub struct Media {
    path: PathBuf,
    tools: Tools,
    wake: Wake,
    probe: Later<Option<Probe>>,
    player: Option<Player>,
}

impl Media {
    fn new(path: &Path, tools: &Tools, wake: Wake) -> Self {
        let (asked, with) = (path.to_owned(), tools.clone());
        Self {
            path: path.to_owned(),
            tools: tools.clone(),
            wake: wake.clone(),
            probe: Later::new(wake, move |cancel| media::probe(&asked, &with, cancel)),
            player: None,
        }
    }

    /// What it is, and what plays it in a place `width` pixels wide. [`Answer::Lost`] when it
    /// cannot be played.
    pub fn get(&mut self, width: u32) -> Answer<(&Probe, &mut Player)> {
        let probe = match self.probe.get() {
            Answer::Waiting => return Answer::Waiting,
            Answer::Lost | Answer::Ready(None) => return Answer::Lost,
            Answer::Ready(Some(probe)) => probe,
        };
        let [least, most] = FILM_WIDTHS;
        let player = self.player.get_or_insert_with(|| {
            let width = width.clamp(least, most);
            Player::new(&self.path, probe, width, &self.tools, self.wake.clone())
        });
        Answer::Ready((probe, player))
    }
}
