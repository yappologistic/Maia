//! EPUB: what the book is called, its cover and its chapters in the order they are read.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use maia_base::uri;
use maia_base::work::Cancel;

use super::xml::{Piece, pieces, plain};
use super::{ReadMember, chapter, is_page};
use crate::picture::{self, Picture};

/// How much of a book is shown, in bytes of text. A whole novel is less.
pub(super) const MOST_TEXT: usize = 400 << 10;
/// The largest chapter that is read.
const LARGEST_CHAPTER: usize = 4 << 20;
/// Chapters read at most: a book of empty ones would never fill the text.
const MOST_CHAPTERS: usize = 2000;
/// The largest cover, as a file.
const LARGEST_COVER: usize = 32 << 20;

/// A book as its preview shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    /// Its title, empty when it says none.
    pub title: String,
    /// Who wrote it, empty when it does not say.
    pub author: String,
    /// Its cover, at most as large as was asked for.
    pub cover: Option<Picture>,
    /// Its chapters as one Markdown text. A note at the end says when it is not all.
    pub text: String,
}

/// Reads a book for its preview, or says why it cannot be shown. The cover fits a square of
/// `cover` pixels.
pub(crate) fn read_book(read: ReadMember<'_>, cover: u32, cancel: &Cancel) -> Result<Book, String> {
    let text = |path: &Path| {
        let bytes = read(path, LARGEST_CHAPTER)?;
        Ok::<_, String>(String::from_utf8_lossy(&bytes).into_owned())
    };
    let container = text(Path::new("META-INF/container.xml")).map_err(|_| "Not an EPUB book")?;
    let place = package_place(&container).ok_or("Not an EPUB book")?;
    let package = Package::read(&text(&place)?, &place);
    let cover = package
        .cover
        .and_then(|path| picture::decode(&read(&path, LARGEST_COVER).ok()?, cover));
    let mut shown = String::new();
    for path in package.chapters.iter().take(MOST_CHAPTERS) {
        if cancel.is_cancelled() {
            break;
        }
        // One that is missing leaves the others.
        let chapter = text(path).map(|xhtml| chapter::markdown(&xhtml));
        let Some(chapter) = chapter.ok().filter(|chapter| !chapter.is_empty()) else {
            continue;
        };
        if !shown.is_empty() {
            shown.push_str("---\n\n");
        }
        shown.push_str(&chapter);
        if shown.len() > MOST_TEXT {
            cut(&mut shown, "book");
            break;
        }
    }
    Ok(Book {
        title: package.title,
        author: package.author,
        cover,
        text: shown,
    })
}

/// Ends the text of a `what` behind the last paragraph that fits, and says so.
pub(super) fn cut(text: &mut String, what: &str) {
    let fits = text.floor_char_boundary(MOST_TEXT);
    let end = text
        .get(..fits)
        .and_then(|fits| fits.rfind("\n\n"))
        .unwrap_or(fits);
    text.truncate(end);
    let note = ["\n\n*The rest of the ", what, " is not shown here.*\n"];
    text.extend(note);
}

/// Where the description of the book is, as its container says.
fn package_place(container: &str) -> Option<PathBuf> {
    pieces(container).find_map(|piece| match piece {
        Piece::Tag(tag) if tag.name == "rootfile" => tag.attribute("full-path").map(PathBuf::from),
        _ => None,
    })
}

/// The description of a book. Paths are those inside its archive.
#[derive(Debug, Default, PartialEq, Eq)]
struct Package {
    title: String,
    author: String,
    cover: Option<PathBuf>,
    chapters: Vec<PathBuf>,
}

/// A file of the book.
struct Item {
    address: String,
    kind: String,
    is_cover: bool,
}

#[derive(Clone, Copy)]
enum Field {
    Title,
    Author,
}

impl Package {
    fn read(text: &str, place: &Path) -> Self {
        let base = place.parent().unwrap_or(Path::new(""));
        let mut package = Self::default();
        let mut items: HashMap<String, Item> = HashMap::new();
        let (mut order, mut named_cover) = (vec![], None);
        let mut field = None;
        for piece in pieces(text) {
            let tag = match piece {
                Piece::Text(text) => {
                    match field {
                        Some(Field::Title) => package.title.push_str(plain(text).trim()),
                        Some(Field::Author) => package.author.push_str(plain(text).trim()),
                        None => {}
                    }
                    continue;
                }
                Piece::Tag(tag) => tag,
            };
            if tag.closes {
                field = None;
                continue;
            }
            let attribute = |name| tag.attribute(name).unwrap_or_default();
            match tag.name {
                "item" => {
                    let address = attribute("href");
                    let item = Item {
                        // Without the place in the file that some name.
                        address: address.split('#').next().unwrap_or_default().to_owned(),
                        kind: attribute("media-type"),
                        is_cover: attribute("properties")
                            .split_whitespace()
                            .any(|property| property == "cover-image"),
                    };
                    items.entry(attribute("id")).or_insert(item);
                }
                "itemref" => order.extend(tag.attribute("idref")),
                "meta" if attribute("name") == "cover" => named_cover = tag.attribute("content"),
                "title" if package.title.is_empty() && !tag.empty => field = Some(Field::Title),
                "creator" if package.author.is_empty() && !tag.empty => field = Some(Field::Author),
                _ => {}
            }
        }
        package.cover = items
            .values()
            .find(|item| item.is_cover)
            .or_else(|| items.get(&named_cover?))
            .filter(|item| item.kind.starts_with("image/") || is_page(Path::new(&item.address)))
            .map(|item| inside(base, &item.address));
        let is_text = |item: &&Item| {
            let ends = |end: &str| item.address.ends_with(end);
            item.kind.contains("html") || ends("html") || ends(".htm")
        };
        package.chapters = order
            .iter()
            .filter_map(|id| items.get(id))
            .filter(is_text)
            .map(|item| inside(base, &item.address))
            .collect();
        package
    }
}

/// An address in the book, such as `../text/one%20two.xhtml`, as a path in its archive.
pub(super) fn inside(base: &Path, address: &str) -> PathBuf {
    let address = uri::unescape(address);
    let mut path = PathBuf::new();
    for part in base.join(&*String::from_utf8_lossy(&address)).components() {
        match part {
            Component::ParentDir => {
                path.pop();
            }
            Component::Normal(name) => path.push(name),
            _ => {}
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_says_what_the_book_is_made_of() {
        let text = r#"<?xml version="1.0"?><!-- <item id="no"/> -->
<package><metadata><dc:title>Rain &amp; <![CDATA[Wind]]></dc:title><dc:title>Second</dc:title>
<dc:creator>A. Writer</dc:creator><meta name="cover" content="c"/></metadata>
<manifest><item id="c" href="../art/front%20page.JPG" media-type="image/jpeg"/>
<item href='two.xhtml' id='2' media-type='application/xhtml+xml'/>
<item id="1" href="text/one.html#top" media-type="x"/>
<item id="css" href="a.css" media-type="text/css"/></manifest>
<spine><itemref idref="1"/><itemref idref="css"/><itemref idref="gone"/><itemref idref="2"/></spine>
</package>"#;
        let package = Package::read(text, Path::new("OEBPS/book.opf"));
        assert_eq!(
            (package.title.as_str(), package.author.as_str()),
            ("Rain &Wind", "A. Writer")
        );
        assert_eq!(package.cover, Some("art/front page.JPG".into()));
        let chapters = ["OEBPS/text/one.html", "OEBPS/two.xhtml"].map(PathBuf::from);
        assert_eq!(package.chapters, chapters);
        // The newer way of naming a cover goes first.
        let newer = text.replace("id=\"css\"", "id=\"css\" properties=\"x cover-image\"");
        let newer = newer.replace(
            "a.css\" media-type=\"text/css",
            "b.png\" media-type=\"image/png",
        );
        let package = Package::read(&newer, Path::new("book.opf"));
        assert_eq!(package.cover, Some("b.png".into()));
    }

    #[test]
    fn no_address_leads_out_of_the_book() {
        assert_eq!(inside(Path::new("a"), "../../../etc/x"), Path::new("etc/x"));
        assert_eq!(inside(Path::new("a"), "/etc/x"), Path::new("etc/x"));
    }

    #[test]
    fn a_long_book_is_cut_between_paragraphs() {
        let mut text = "ä long paragraph.\n\n".repeat(MOST_TEXT / 10);
        cut(&mut text, "book");
        assert!(text.len() < MOST_TEXT + 100);
        assert!(text.ends_with("paragraph.\n\n*The rest of the book is not shown here.*\n"));
    }
}
