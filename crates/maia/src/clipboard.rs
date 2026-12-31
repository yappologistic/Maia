//! Files on the clipboard, as other file managers put them there and read them.

use std::path::PathBuf;
use std::rc::Rc;

use maia_base::{can, uri};
use rune::{ClipboardOffer, Tx};

use crate::app::App;

/// What GNOME's apps and those that follow them use: the verb, then an address to a line.
const GNOME: &str = "x-special/gnome-copied-files";
/// What everything reads.
const LIST: &str = "text/uri-list";
/// What KDE's apps read besides, to tell cut from copied.
const KDE_CUT: &str = "application/x-kde-cutselection";
const TEXT: &str = "text/plain;charset=utf-8";
/// Where the system's file manager says whether what is in the list was cut. The made-up clipboard
/// of the tests takes no name with a blank in it, so there it has another one.
const NOTE: Option<&str> = if cfg!(test) {
    Some("x-test/cut-note")
} else {
    can::CUT_NOTE
};
/// Pictures taken as they are, the best first.
const PICTURES: [&str; 6] = [
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/avif",
    "image/gif",
    "image/bmp",
];

/// What was found there.
pub enum Files {
    /// Files, and whether they were cut.
    Some {
        /// Where they are.
        paths: Vec<PathBuf>,
        /// Whether they move.
        cut: bool,
        /// Whether it was another program that cut them. Its cut is over once they were pasted.
        theirs: bool,
    },
    /// Something that can be put into a file.
    Bytes {
        /// Its type.
        kind: String,
        /// All of it.
        bytes: Vec<u8>,
    },
    /// Nothing that can be pasted here.
    None,
}

/// `paths` in every form that others read.
pub fn offer(paths: &[PathBuf], cut: bool) -> ClipboardOffer {
    let list = addresses(paths);
    let text: Vec<String> = paths
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    ClipboardOffer::new()
        .text(text.join("\n"))
        .mime(GNOME, gnome(&list, cut).into_bytes())
        .mime(LIST, (list.join("\r\n") + "\r\n").into_bytes())
        .mime(KDE_CUT, if cut { b"1".to_vec() } else { b"0".to_vec() })
}

fn addresses(paths: &[PathBuf]) -> Vec<String> {
    paths.iter().map(|path| uri::from_path(path)).collect()
}

fn gnome(list: &[String], cut: bool) -> String {
    format!("{}\n{}", if cut { "cut" } else { "copy" }, list.join("\n"))
}

/// The files in what GNOME's apps write.
fn read_gnome(text: &str) -> Option<Files> {
    let mut lines = text.lines();
    let cut = match lines.next()?.trim() {
        "cut" => true,
        "copy" => false,
        _ => return None,
    };
    let paths = files(lines);
    some(paths, cut)
}

fn some(paths: Vec<PathBuf>, cut: bool) -> Option<Files> {
    let theirs = false;
    (!paths.is_empty()).then_some(Files::Some { paths, cut, theirs })
}

/// Whether a note says plainly that files move: it is a number whose bits are what may be done, 1
/// being to copy and 2 to move.
fn says_move(note: &[u8]) -> bool {
    let bits = note.first_chunk().map(|bits| u32::from_le_bytes(*bits));
    bits.is_some_and(|bits| bits & 0b11 == 0b10)
}

/// The files among addresses; lines that begin with a # are remarks.
fn files<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<PathBuf> {
    named(lines).filter_map(uri::to_path).collect()
}

fn named<'a>(lines: impl Iterator<Item = &'a str>) -> impl Iterator<Item = &'a str> {
    lines
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

/// Reads the clipboard and gives `found` what is there.
pub fn read(tx: &mut Tx, found: impl Fn(&mut App, Files, &mut Tx) + 'static) {
    // One form after another, the ones that say most first.
    let mut forms = vec![GNOME, LIST];
    forms.extend(PICTURES);
    forms.push(TEXT);
    forms.reverse();
    next(tx, forms, Rc::new(found));
}

/// Reads the last of `forms`, then the one before it when there is nothing in that.
type Found = Rc<dyn Fn(&mut App, Files, &mut Tx)>;

fn next(tx: &mut Tx, mut forms: Vec<&'static str>, found: Found) {
    let Some(form) = forms.pop() else { return };
    tx.read_clipboard_format(form, move |app: &mut App, bytes: Option<Vec<u8>>, tx| {
        let bytes = bytes.filter(|bytes| !bytes.is_empty());
        let read = bytes.and_then(|bytes| {
            // What was copied in this window needs no address: that of a share of Windows is not
            // followed, as it may come from anybody.
            let is_it = |paths: &[PathBuf], cut| gnome(&addresses(paths), cut).as_bytes() == bytes;
            let here = (form == GNOME).then(|| app.copied_here(is_it)).flatten();
            let files = match here {
                Some((paths, cut)) => some(paths, cut),
                None => take(form, &bytes),
            };
            files.map(|files| (files, bytes))
        });
        match (read, NOTE) {
            (Some((Files::Some { paths, .. }, list)), Some(note)) if form == LIST => {
                cut_or_copied(tx, note, paths, list, found);
            }
            (Some((files, _)), _) => found(app, files, tx),
            (None, _) if forms.is_empty() => found(app, Files::None, tx),
            (None, _) => next(tx, forms, found),
        }
    });
}

/// Gives `found` the `paths` of the clipboard's `list`, which were cut when `note` says so.
fn cut_or_copied(
    tx: &mut Tx,
    note: &'static str,
    paths: Vec<PathBuf>,
    list: Vec<u8>,
    found: Found,
) {
    // Of a cut that can only be pasted in part, as one from a share of Windows, the rest would stay
    // behind without a word. A copy leaves everything where it is, and still cut.
    let is_all = named(String::from_utf8_lossy(&list).lines()).count() == paths.len();
    let give = move |app: &mut App, cut, tx: &mut Tx| {
        let theirs = cut;
        found(app, Files::Some { paths, cut, theirs }, tx);
    };
    tx.read_clipboard_format(note, move |app: &mut App, said: Option<Vec<u8>>, tx| {
        if !is_all || !said.is_some_and(|said| says_move(&said)) {
            return give(app, false, tx);
        }
        // Something else may have come onto the clipboard since the list was read, and then it is
        // that which was cut. What was only copied never moves.
        tx.read_clipboard_format(LIST, move |app: &mut App, again: Option<Vec<u8>>, tx| {
            give(app, again == Some(list), tx);
        });
    });
}

fn take(form: &str, bytes: &[u8]) -> Option<Files> {
    let text = String::from_utf8_lossy(bytes);
    // Files that cannot be reached are nothing to paste. The text beside them is only their path.
    let far = || {
        let mut all = named(text.lines());
        all.any(|line| line.starts_with("file:"))
            .then_some(Files::None)
    };
    match form {
        GNOME => read_gnome(&text).or_else(far),
        LIST => some(files(text.lines()), false).or_else(far),
        _ => Some(Files::Bytes {
            kind: form.to_owned(),
            bytes: bytes.to_owned(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_that_gnome_cut_are_read_back() {
        let paths = ["a b", "c"].map(|name| std::env::temp_dir().join(name));
        let list = paths.each_ref().map(|path| uri::from_path(path));
        assert!(list[0].ends_with("/a%20b"));
        let Some(Files::Some {
            paths: read, cut, ..
        }) = read_gnome(&gnome(&list, true))
        else {
            panic!("no files");
        };
        assert!(cut);
        assert_eq!(read, paths);
        assert!(read_gnome("move\nfile:///tmp/c").is_none());
        assert!(read_gnome("copy\n").is_none());
    }

    #[test]
    fn only_a_note_that_says_move_and_not_copy_moves() {
        assert!(says_move(&[2, 0, 0, 0]));
        // As the memory it is in may be longer than what was written.
        assert!(says_move(&[2, 0, 0, 0, 9, 9, 9, 9]));
        maia_testkit::cases(500, |dice| {
            let note = dice.bytes(8);
            let bits = |bit| note.len() >= 4 && note[0] & bit != 0;
            assert_eq!(says_move(&note), bits(2) && !bits(1));
        });
    }

    #[test]
    fn a_list_of_addresses_skips_remarks_and_what_is_no_file() {
        let a = std::env::temp_dir().join("a");
        let list = format!(
            "# from a browser\r\n{}\r\nhttps://example.com/b\r\n",
            uri::from_path(&a)
        );
        let Some(Files::Some { paths, cut, .. }) = take(LIST, list.as_bytes()) else {
            panic!("no files")
        };
        assert!(!cut);
        assert_eq!(paths, [a]);
        assert!(take(LIST, b"https://example.com/").is_none());
    }
}
