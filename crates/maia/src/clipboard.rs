//! Files on the clipboard, as other file managers put them there and read them.

use std::path::PathBuf;
use std::rc::Rc;

use maia_base::uri;
use rune::{ClipboardOffer, Tx};

use crate::app::App;

/// What GNOME's apps and those that follow them use: the verb, then an address to a line.
const GNOME: &str = "x-special/gnome-copied-files";
/// What everything reads.
const LIST: &str = "text/uri-list";
/// What KDE's apps read besides, to tell cut from copied.
const KDE_CUT: &str = "application/x-kde-cutselection";
const TEXT: &str = "text/plain;charset=utf-8";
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
    (!paths.is_empty()).then_some(Files::Some { paths, cut })
}

/// The files among addresses; lines that begin with a # are remarks.
fn files<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<PathBuf> {
    lines
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .filter_map(uri::to_path)
        .collect()
}

/// Reads the clipboard and gives `found` what is there.
pub fn read(tx: &mut Tx, found: impl Fn(&mut App, Files) + 'static) {
    // One form after another, the ones that say most first.
    let mut forms = vec![GNOME, LIST];
    forms.extend(PICTURES);
    forms.push(TEXT);
    forms.reverse();
    next(tx, forms, Rc::new(found));
}

/// Reads the last of `forms`, then the one before it when there is nothing in that.
type Found = Rc<dyn Fn(&mut App, Files)>;

fn next(tx: &mut Tx, mut forms: Vec<&'static str>, found: Found) {
    let Some(form) = forms.pop() else { return };
    tx.read_clipboard_format(form, move |app: &mut App, bytes: Option<Vec<u8>>, tx| {
        let bytes = bytes.filter(|bytes| !bytes.is_empty());
        let read = bytes.and_then(|bytes| {
            // What was copied in this window needs no address: that of a share of Windows is not
            // followed, as it may come from anybody.
            let is_it = |paths: &[PathBuf], cut| gnome(&addresses(paths), cut).as_bytes() == bytes;
            let here = (form == GNOME).then(|| app.copied_here(is_it)).flatten();
            match here {
                Some((paths, cut)) => some(paths, cut),
                None => take(form, &bytes),
            }
        });
        match read {
            Some(files) => found(app, files),
            None if forms.is_empty() => found(app, Files::None),
            None => next(tx, forms, found),
        }
    });
}

fn take(form: &str, bytes: &[u8]) -> Option<Files> {
    match form {
        GNOME => read_gnome(&String::from_utf8_lossy(bytes)),
        LIST => some(files(String::from_utf8_lossy(bytes).lines()), false),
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
        let Some(Files::Some { paths: read, cut }) = read_gnome(&gnome(&list, true)) else {
            panic!("no files");
        };
        assert!(cut);
        assert_eq!(read, paths);
        assert!(read_gnome("move\nfile:///tmp/c").is_none());
        assert!(read_gnome("copy\n").is_none());
    }

    #[test]
    fn a_list_of_addresses_skips_remarks_and_what_is_no_file() {
        let a = std::env::temp_dir().join("a");
        let list = format!(
            "# from a browser\r\n{}\r\nhttps://example.com/b\r\n",
            uri::from_path(&a)
        );
        let Some(Files::Some { paths, cut }) = take(LIST, list.as_bytes()) else {
            panic!("no files")
        };
        assert!(!cut);
        assert_eq!(paths, [a]);
        assert!(take(LIST, b"https://example.com/").is_none());
    }
}
