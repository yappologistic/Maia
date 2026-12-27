use std::path::{Path, PathBuf};

use maia_base::work::Cancel;

use super::xml::{Piece, pieces, plain};
use super::*;
use crate::picture::encode_png;
use crate::testing::plain as one_colour;

fn tag_attribute(text: &str, name: &str) -> Option<String> {
    pieces(text).find_map(|piece| match piece {
        Piece::Tag(tag) => tag.attribute(name),
        Piece::Text(_) => None,
    })
}

#[test]
fn xml_is_read_as_books_write_it() {
    let names = |text| {
        let name = |piece| match piece {
            Piece::Tag(tag) => format!(
                "{}{}{}",
                if tag.closes { "/" } else { "" },
                tag.name,
                if tag.empty { "/" } else { "" }
            ),
            Piece::Text(text) => format!("'{text}'"),
        };
        pieces(text).map(name).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(
        names("<?xml a>b?><!DOCTYPE x><x:p a='1>2'>one<br/><!-- <b> -->two</x:p>"),
        "p 'one' br/ 'two' /p"
    );
    assert_eq!(names("<p unclosed"), "");
    assert_eq!(names("<p a=\"never closed>one</p>two"), "p 'one' /p 'two'");
    let tag = r#"<a checked b = "&quot;1&#x41;" xlink:href='&amp;x' plain=3 e="">"#;
    let of = |name| tag_attribute(tag, name);
    assert_eq!(of("b").as_deref(), Some("\"1A"));
    assert_eq!(of("href").as_deref(), Some("&x"));
    assert_eq!(
        (of("plain").as_deref(), of("e").as_deref()),
        (Some("3"), Some(""))
    );
    assert_eq!(of("checked"), None);
    assert_eq!(
        plain("a & b &nonsense; &#0; &mdash;&"),
        "a & b &nonsense; &#0; —&"
    );
}

#[test]
fn a_chapter_keeps_its_shape() {
    let xhtml = "<html><head><title>No</title><style>p{}</style><hr/></head><body>
<h2>One
 heading</h2><p>Some <i>words</i>&nbsp;and *stars*.</p><p/>
<ul><li>an item</li><li>1. more</li></ul>
<blockquote><p>said</p></blockquote><blockquote/><p>- no list</p><hr/>12. No list</body></html>";
    assert_eq!(
        chapter::markdown(xhtml),
        "## One heading\n\nSome words and \\*stars\\*.\n\n- an item\n\n- 1\\. more\n\n\
         > said\n\n\\- no list\n\n---\n\n12\\. No list\n\n"
    );
}

/// An archive that is a list of files.
fn archive(files: &[(&str, &[u8])]) -> impl Fn(&Path, usize) -> Result<Vec<u8>, String> + use<> {
    let files: Vec<(PathBuf, Vec<u8>)> = files
        .iter()
        .map(|(name, bytes)| (name.into(), bytes.to_vec()))
        .collect();
    move |path, most| {
        let found = files
            .iter()
            .find(|(name, _)| name == path)
            .ok_or("No such file")?;
        if found.1.len() > most {
            return Err("Too large".to_owned());
        }
        Ok(found.1.clone())
    }
}

#[test]
fn a_book_is_its_cover_and_its_chapters() {
    let cover = encode_png(&one_colour(40, 80, [9, 8, 7, 255]), &[]).unwrap();
    let package = r#"<title>T</title><creator>C</creator>
<item id="c" href="c.png" media-type="image/png" properties="cover-image"/>
<item id="1" href="1.xhtml"/><item id="2" href="2.xhtml"/><item id="3" href="3.xhtml"/>
<itemref idref="1"/><itemref idref="3"/><itemref idref="2"/>"#;
    let read = archive(&[
        (
            "META-INF/container.xml",
            br#"<rootfile full-path="in/b.opf"/>"#,
        ),
        ("in/b.opf", package.as_bytes()),
        ("in/1.xhtml", b"<p>one</p>"),
        ("in/2.xhtml", b"<p>two</p>"),
        ("in/c.png", &cover),
    ]);
    let book = read_book(&read, 20, &Cancel::new()).unwrap();
    assert_eq!((book.title.as_str(), book.author.as_str()), ("T", "C"));
    assert_eq!(book.cover.unwrap().pixels.size(), [10, 20]);
    assert_eq!(
        book.text, "one\n\n---\n\ntwo\n\n",
        "a missing chapter leaves the others"
    );
    // A long one ends where enough of it is shown, and the rest is not read.
    let long = "<p>A line of a long book.</p>".repeat(9000);
    let files = [
        (
            "META-INF/container.xml",
            &br#"<rootfile full-path="b.opf"/>"#[..],
        ),
        ("b.opf", br#"<item id="1" href="1.xhtml"/>"#),
        ("1.xhtml", long.as_bytes()),
    ];
    let package = [files[1].1, &br#"<itemref idref="1"/>"#.repeat(50)].concat();
    let files = [files[0], ("b.opf", &package), files[2]];
    let (read, asked) = (archive(&files), std::cell::Cell::new(0));
    let counting = |path: &Path, most: usize| {
        asked.set(asked.get() + 1);
        read(path, most)
    };
    let book = read_book(&counting, 20, &Cancel::new()).unwrap();
    assert!(book.text.ends_with("not shown here.*\n") && book.text.len() < 500_000);
    assert_eq!(asked.get(), 4, "the package and two chapters");
    let none = read_book(&archive(&[]), 20, &Cancel::new());
    assert_eq!(none.unwrap_err(), "Not an EPUB book");
}

#[test]
fn the_pages_of_a_comic_come_in_order() {
    let files = [
        "c/page10.jpg",
        "c/page2.JPG",
        "c/Page1.png",
        "c/page3.webp",
        "__MACOSX/c/page1.png",
        "c/.page1.png",
        "c/notes.txt",
    ];
    let pages = comic_pages(files.map(PathBuf::from));
    let names: Vec<_> = pages.iter().map(|page| page.file_name().unwrap()).collect();
    assert_eq!(
        names,
        ["Page1.png", "page2.JPG", "page3.webp", "page10.jpg"]
    );
    let png = encode_png(&one_colour(40, 80, [9, 8, 7, 255]), &[]).unwrap();
    let read = archive(&[("c/Page1.png", &png)]);
    assert_eq!(
        comic_page(&read, Path::new("c/Page1.png"), 40)
            .unwrap()
            .pixels
            .size(),
        [20, 40]
    );
    assert_eq!(comic_page(&read, Path::new("c/page2.JPG"), 40), None);
}
