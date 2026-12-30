use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::tool::Tools;

use super::*;
use crate::picture::encode_png;
use crate::sys;
use crate::testing::{Folder, is_running, plain, wait};

/// An archive whose files are those in a folder.
#[derive(Debug)]
struct Unpacked;

impl Archive for Unpacked {
    fn files(&self, path: &Path) -> Result<Vec<PathBuf>, String> {
        let folder = path.with_extension("folder");
        let files = std::fs::read_dir(folder).map_err(|error| error.to_string())?;
        Ok(files
            .flatten()
            .map(|file| file.file_name().into())
            .collect())
    }

    fn read(&self, path: &Path, member: &Path, _: usize) -> Result<Vec<u8>, String> {
        let path = path.with_extension("folder").join(member);
        std::fs::read(path).map_err(|error| error.to_string())
    }
}

fn means(folder: &Folder) -> Means {
    Means {
        tools: Tools::stand_ins(&folder.join("bin")),
        documents: folder.join("documents"),
        fonts: None,
        archive: Some(Arc::new(Unpacked)),
    }
}

fn open(folder: &Folder, name: &str, mime: &str, has_thumbnail: bool) -> Option<Preview> {
    let path = folder.join(name);
    let subject = Subject {
        path: &path,
        mime,
        has_thumbnail,
    };
    Preview::open(subject, &means(folder), 1.0, Wake::none())
}

/// A program that draws pages: page 7 is damaged, page 9 takes for ever, and each is as many
/// pixels wide as its number.
const POPPLER: &str = r#"here=$(dirname "$0"); echo "$2 $7" >> "$here/drawn"
[ "$2" = 7 ] && exit 1
[ "$2" = 9 ] && { echo $$ > "$here/child"; exec sleep 60; }
printf 'P6 %s 1 255\n' "$2"; head -c $(($2 * 3)) /dev/zero"#;

fn poppler(folder: &Folder, pages: u32) {
    folder.program("pdftoppm", POPPLER);
    let count = format!("echo x >> \"$(dirname \"$0\")/opened\"; echo 'Pages:  {pages}'");
    folder.program("pdfinfo", &count);
}

fn drawn(folder: &Folder) -> String {
    std::fs::read_to_string(folder.join("bin/drawn"))
        .unwrap_or_default()
        .replace('\n', ",")
}

/// Shows pages until it is this one.
fn wait_for(pages: &mut Pages, number: u32) -> Page {
    wait(|| match pages.show(512) {
        Shown::Page(page) if page.number == number => Some(page),
        _ => None,
    })
}

#[test]
fn a_file_is_shown_as_what_it_is() {
    let folder = Folder::new();
    let kind = |name: &str, mime: &str, has_thumbnail: bool| match open(
        &folder,
        name,
        mime,
        has_thumbnail,
    ) {
        Some(Preview::Picture) => "picture",
        Some(Preview::Pages(_)) => "pages",
        Some(Preview::Book(_)) => "book",
        Some(Preview::Font(_)) => "font",
        Some(Preview::Media(_)) => "media",
        Some(Preview::Note(_)) => "note",
        None => "none",
    };
    assert_eq!(
        kind("a.pdf", "application/pdf", true),
        if sys::pdf::CAN { "pages" } else { "picture" },
        "without Poppler"
    );
    assert_eq!(kind("a.mp4", "video/mp4", true), "picture");
    assert_eq!(kind("a.heic", "image/heif", false), "note");
    poppler(&folder, 1);
    folder.program("ffprobe", "exit 1");
    let all = [
        ("a.png", "image/png", "picture"),
        ("a.PDF", "x", "pages"),
        ("scan", "application/pdf", "pages"),
        ("a.cbz", "application/zip", "pages"),
        ("a.epub", "application/epub+zip", "book"),
        ("a.woff2", "font/woff2", "font"),
        ("a.mp4", "video/mp4", "media"),
        ("a.flac", "audio/flac", "media"),
        // Without a program that draws its pages, but for a system that does.
        (
            "a.docx",
            "x",
            if can::DRAWS_DOCUMENTS {
                "picture"
            } else {
                "book"
            },
        ),
        ("a.doc", "x", "picture"),
    ];
    for (name, mime, wanted) in all {
        assert_eq!(kind(name, mime, true), wanted, "{name}");
    }
    assert_eq!(kind("a.xlsx", "x", false), "book");
    assert_eq!(kind("a.doc", "x", false), "note");
    folder.program("soffice", "exit 1");
    assert_eq!(kind("a.docx", "x", true), "pages");
    assert_eq!(kind("a.txt", "text/plain", false), "none");
}

#[test]
fn pages_are_turned_and_the_next_one_is_there_already() {
    let folder = Folder::new();
    poppler(&folder, 3);
    let Some(Preview::Pages(mut pages)) = open(&folder, "a.pdf", "", true) else {
        panic!("a PDF has pages");
    };
    pages.turn(1);
    assert_eq!(pages.page(), 1, "how many there are is not known yet");
    let first = wait_for(&mut pages, 1);
    assert_eq!((first.pixels.size(), pages.count()), ([1, 1], Some(3)));
    wait(|| (drawn(&folder) == "1 512,2 512,").then_some(()));
    pages.turn(1);
    assert_eq!(wait_for(&mut pages, 2).pixels.size(), [2, 1]);
    pages.turn(5);
    assert_eq!(pages.page(), 3);
    wait_for(&mut pages, 3);
    pages.turn(-1);
    let Shown::Page(page) = pages.show(512) else {
        panic!("it is kept");
    };
    assert_eq!(page.number, 2);
    assert_eq!(drawn(&folder), "1 512,2 512,3 512,", "each was drawn once");
    let opened = std::fs::read_to_string(folder.join("bin/opened")).unwrap();
    assert_eq!(opened, "x\n", "and the document opened once");
    // Another size: this one stays until it is there.
    assert!(matches!(pages.show(1024), Shown::Page(same) if same.id == page.id));
    wait(|| match pages.show(1024) {
        Shown::Page(sharper) if sharper.id != page.id => Some(()),
        _ => None,
    });
}

#[test]
fn a_page_that_is_left_is_not_drawn_to_its_end() {
    let folder = Folder::new();
    poppler(&folder, 12);
    let Some(Preview::Pages(mut pages)) = open(&folder, "a.pdf", "", true) else {
        panic!("a PDF has pages");
    };
    wait_for(&mut pages, 1);
    pages.go_to(7);
    let why = wait(|| match pages.show(512) {
        Shown::Failed(why) => Some(why),
        _ => None,
    });
    assert_eq!(why, "This page can't be shown");
    pages.go_to(9);
    let child = wait(|| {
        pages.show(512);
        let child = std::fs::read_to_string(folder.join("bin/child")).ok()?;
        child.ends_with('\n').then_some(child)
    });
    let begun = Instant::now();
    pages.go_to(11);
    wait_for(&mut pages, 11);
    assert!(begun.elapsed() < Duration::from_secs(5));
    assert!(!is_running(&child), "the program was ended");
}

#[test]
fn a_document_that_cannot_be_opened_says_why() {
    let folder = Folder::new();
    poppler(&folder, 0);
    folder.program("soffice", "exit 1");
    folder.file("a.docx", "x");
    folder.file("empty.folder/notes.txt", "x");
    let all = [
        ("a.pdf", "Can't render this PDF"),
        ("a.docx", "Can't preview this document"),
        ("empty.cbz", "Can't show this comic"),
    ];
    for (name, wanted) in all {
        let Some(Preview::Pages(mut pages)) = open(&folder, name, "", true) else {
            panic!("{name} has pages");
        };
        let why = wait(|| match pages.show(512) {
            Shown::Failed(why) => Some(why),
            _ => None,
        });
        assert_eq!(why, wanted);
        assert_eq!(pages.count(), None);
    }
}

#[test]
fn a_comic_is_read_page_by_page() {
    let folder = Folder::new();
    for (name, width) in [("p10.png", 30), ("p2.png", 20)] {
        let png = encode_png(&plain(width, 10, [1, 2, 3, 255]), &[]).unwrap();
        folder.file(&format!("a.folder/{name}"), png);
    }
    let Some(Preview::Pages(mut pages)) = open(&folder, "a.cbz", "", true) else {
        panic!("a comic has pages");
    };
    assert_eq!(wait_for(&mut pages, 1).pixels.width(), 20);
    pages.turn(1);
    assert_eq!(wait_for(&mut pages, 2).pixels.width(), 30);
}

#[test]
fn pages_are_as_sharp_as_the_place_they_are_shown_in() {
    // An upright page in a wide place is as high as that, and one in a narrow place as wide.
    assert_eq!(
        page_side([1000.0, 640.0], 1.0),
        1024,
        "a page that lies fills it"
    );
    assert_eq!(page_side([400.0, 1024.0], 1.0), 640);
    assert_eq!(page_side([400.0, 1024.0], 2.0), 1152);
    assert_eq!(
        [page_side([1.0, 1.0], 1.0), page_side([9e9, 9e9], 9.0)],
        [256, 2560]
    );
}

#[test]
fn a_film_is_played_once_it_is_known() {
    let folder = Folder::new();
    folder.program(
        "ffprobe",
        r#"case "$*" in *bad*) exit 1;; esac
echo '
streams.stream.0.codec_type="video"
streams.stream.0.codec_name="h264"
streams.stream.0.width=4000
streams.stream.0.height=2000
format.duration="12.5"'"#,
    );
    let film = |name| match open(&folder, name, "video/mp4", true) {
        Some(Preview::Media(media)) => media,
        _ => panic!("a film is played"),
    };
    folder.file("a.mp4", "x");
    let mut media = film("a.mp4");
    let size = wait(|| match media.get(5000) {
        Answer::Ready((probe, player)) => Some((probe.duration, player.size())),
        _ => None,
    });
    assert_eq!(size, (12.5, Some([1280, 640])));
    let mut media = film("bad.mp4");
    wait(|| matches!(media.get(500), Answer::Lost).then_some(()));
}

#[test]
fn an_answer_that_nobody_waits_for_is_given_up() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let later = Later::new(Wake::none(), move |cancel| {
        while !cancel.is_cancelled() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let _ = sender.send(());
    });
    drop(later);
    receiver.recv_timeout(Duration::from_secs(10)).unwrap();
}
