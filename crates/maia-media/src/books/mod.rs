//! Books and comics. An EPUB is an archive of chapters, which are shown as one text; a comic is
//! an archive of pictures, shown page by page.
//!
//! How an archive is read is not known here: whoever asks brings a [`ReadMember`] or an
//! [`Archive`].

mod chapter;
mod epub;
pub(crate) mod office;
#[cfg(test)]
mod tests;
mod xml;

use std::fmt::Debug;
use std::path::{Component, Path, PathBuf};

use maia_base::names::natural;

pub use epub::Book;
pub(crate) use epub::read_book;

use crate::picture::{self, Picture};

/// Reads one file out of an archive, of at most so many bytes, or says why that failed.
pub type ReadMember<'a> = &'a dyn Fn(&Path, usize) -> Result<Vec<u8>, String>;

/// Reads archives, for previews that stay open.
pub trait Archive: Send + Sync + Debug {
    /// The files in the archive at `path`, without its folders.
    fn files(&self, path: &Path) -> Result<Vec<PathBuf>, String>;

    /// One of these files, of at most `most` bytes.
    fn read(&self, path: &Path, member: &Path, most: usize) -> Result<Vec<u8>, String>;
}

/// The largest page of a comic, as a file.
const LARGEST_PAGE: usize = 64 << 20;

/// Whether the extension is one of a book that is shown as text.
pub fn is_book(extension: &str) -> bool {
    extension.eq_ignore_ascii_case("epub")
}

/// Whether the extension is one of a comic.
pub fn is_comic(extension: &str) -> bool {
    extension.eq_ignore_ascii_case("cbz") || extension.eq_ignore_ascii_case("cbr")
}

fn is_page(path: &Path) -> bool {
    const KNOWN: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "bmp"];
    let end = path.extension().and_then(|end| end.to_str());
    end.is_some_and(|end| KNOWN.iter().any(|known| end.eq_ignore_ascii_case(known)))
}

/// The pages of a comic among the files in it, in the order their names count: 2 before 10.
/// Hidden files, which some programs leave there, are none.
pub fn comic_pages(files: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let hidden = |part: Component<'_>| {
        let name = part.as_os_str().as_encoded_bytes();
        name.starts_with(b".") || name == b"__MACOSX"
    };
    let mut pages: Vec<PathBuf> = files
        .into_iter()
        .filter(|path| {
            let mut parts = path.components().filter(|part| *part != Component::CurDir);
            is_page(path) && !parts.any(hidden)
        })
        .collect();
    let name = |path: &Path| path.as_os_str().as_encoded_bytes().to_owned();
    pages.sort_by(|a, b| natural(&name(a), &name(b)));
    pages
}

/// A page of a comic, made to fit a square of `most` pixels.
pub fn comic_page(read: ReadMember<'_>, page: &Path, most: u32) -> Option<Picture> {
    picture::decode(&read(page, LARGEST_PAGE).ok()?, most)
}
