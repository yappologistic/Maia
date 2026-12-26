//! Which files are read for their meaning: writing, and pictures that are someone's.
//!
//! Code, data, settings and logs are left out. An editor searches them better, and their
//! thousands of files drown what people look for.

use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

use maia_base::Sockets;
use maia_base::names::extension_at;
use maia_base::tool::{NOWHERE, Tools};
use maia_base::work::Cancel;
use maia_fs::walk::{Folder, Options, walk};
use rustix::fs::{AtFlags, FileType, StatxFlags, statx};

use super::text::Kind;
use crate::builds::is_output;
use crate::read::is_binary;

/// Files looked at, at most. Each may need a few seconds of the model.
const MOST_FILES: usize = 200_000;
/// The largest files that are read.
const MOST_TEXT: u64 = 4 << 20;
const MOST_PDF: u64 = 60 << 20;
const MOST_PICTURE: u64 = 40 << 20;
/// A picture of fewer bytes is an icon or a blank.
const LEAST_PICTURE: u64 = 6 << 10;
/// Pages of a PDF that are read, and how long that may take.
const PAGES: &str = "60";
const PATIENCE: Duration = Duration::from_secs(60);

/// A folder with this many pictures, nearly all named by a program ("frame 0042"), holds the
/// frames of a video or a dataset: thousands that look the same.
const FRAMES: usize = 40;

const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];
const WRITING: [&str; 11] = [
    "txt", "text", "md", "markdown", "rst", "org", "tex", "adoc", "rtf", "html", "htm",
];

/// Folders of a program's files or of other people's, not entered: packages, vendored and built
/// code, logs of runs.
const NOT_ENTERED: [&str; 27] = [
    "node_modules",
    "bower_components",
    "target",
    "__pycache__",
    "venv",
    "site-packages",
    "build",
    "dist",
    "out",
    "vendor",
    "vendored",
    "third_party",
    "third-party",
    "thirdparty",
    "3rdparty",
    "external",
    "deps",
    "coverage",
    "htmlcov",
    "generated",
    "__generated__",
    "wandb",
    "mlruns",
    "lightning_logs",
    "Pods",
    "DerivedData",
    "lost+found",
];

/// Folders whose pictures are a program's. The writing in them is still read.
const ARTWORK: [&str; 9] = [
    "icons",
    "cursors",
    "squashfs-root",
    "app.asar.unpacked",
    "site-packages",
    "emoji",
    "flags",
    "sprites",
    "pkg",
];

/// A file to read, as it was when the folders were looked through.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Candidate {
    pub(super) path: PathBuf,
    /// When it was written, in seconds since 1970.
    pub(super) modified: i64,
    pub(super) size: u64,
}

fn extension(name: &[u8]) -> Option<String> {
    let extension = name
        .get(extension_at(name)..)
        .filter(|text| !text.is_empty())?;
    Some(std::str::from_utf8(extension).ok()?.to_ascii_lowercase())
}

/// Whether a file is a picture by its name.
pub fn is_picture(path: &Path) -> bool {
    kind(path) == Some(Kind::Picture)
}

/// What kind of file it is by its name; `None` for one that is not read.
pub(super) fn kind(path: &Path) -> Option<Kind> {
    of_name(path.file_name()?.as_bytes())
}

fn of_name(name: &[u8]) -> Option<Kind> {
    let extension = extension(name)?;
    let extension = extension.as_str();
    if extension == "pdf" {
        Some(Kind::Pdf)
    } else if PICTURES.contains(&extension) {
        Some(Kind::Picture)
    } else {
        WRITING.contains(&extension).then_some(Kind::Writing)
    }
}

/// Whether a text by this name belongs to a build or a package and is nobody's writing.
fn is_a_programs(name: &[u8]) -> bool {
    const NAMES: [&str; 9] = [
        "cmakelists.txt",
        "requirements.txt",
        "requirements-dev.txt",
        "constraints.txt",
        "robots.txt",
        "copying",
        "notice",
        "notice.txt",
        "third_party_notices.txt",
    ];
    let name = String::from_utf8_lossy(name).to_ascii_lowercase();
    NAMES.contains(&name.as_str())
        || name.starts_with("license")
        || name.starts_with("licence")
        || name.contains(".min.")
}

/// The files worth reading below the folders, those written last first: they are the likeliest to
/// be looked for. Pictures only with `pictures`.
pub(super) fn find(folders: &[PathBuf], pictures: bool, cancel: &Cancel) -> Vec<Candidate> {
    let options = Options {
        hidden: false,
        other_disks: true,
        // It is work for the background, and the model is what it waits for.
        threads: 1,
    };
    let count = AtomicUsize::new(0);
    let visit = |folder: &mut Folder<'_>, &pictures: &bool, all: &mut Vec<Candidate>| {
        let own = folder.path.file_name().unwrap_or_default();
        let artwork = |name: &str| own.eq_ignore_ascii_case(name);
        let pictures = pictures && !(folder.depth > 0 && ARTWORK.into_iter().any(artwork));
        let here = files(folder, pictures);
        if count.fetch_add(here.len(), Relaxed) + here.len() >= MOST_FILES {
            folder.skip_all();
        }
        all.extend(here);
        for at in 0..folder.names.len() {
            let name = folder.names.name(at);
            if is_output(folder, at) || NOT_ENTERED.iter().any(|no| no.as_bytes() == name) {
                folder.skip(at);
            }
        }
        pictures
    };
    let mut all = Vec::new();
    for folder in folders {
        // A folder that is not there has nothing to read.
        if let Ok(parts) = walk(folder, &options, cancel, pictures, visit) {
            all.extend(parts.into_iter().flatten());
        }
    }
    // The folders may be inside each other.
    all.sort_unstable();
    all.dedup();
    all.sort_by_key(|one| std::cmp::Reverse(one.modified));
    all.truncate(MOST_FILES);
    all
}

/// The files of one folder that are worth reading.
fn files(folder: &Folder<'_>, pictures: bool) -> Vec<Candidate> {
    let mut found = Vec::new();
    let mut frames = (0, 0);
    for at in 0..folder.names.len() {
        let name = folder.names.name(at);
        if folder.names.hidden(at) || folder.names.what(at) != FileType::RegularFile {
            continue;
        }
        let Some(kind) = of_name(name).filter(|_| !is_a_programs(name)) else {
            continue;
        };
        let sizes = match kind {
            Kind::Picture if !pictures => continue,
            Kind::Picture => LEAST_PICTURE..=MOST_PICTURE,
            Kind::Pdf => 1..=MOST_PDF,
            Kind::Writing => 1..=MOST_TEXT,
        };
        let flags = AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT;
        let asked = StatxFlags::SIZE | StatxFlags::MTIME;
        let Ok(about) = statx(folder.open, folder.names.name_c(at), flags, asked) else {
            continue;
        };
        if !sizes.contains(&about.stx_size) {
            continue;
        }
        if kind == Kind::Picture {
            frames.0 += 1;
            frames.1 += usize::from(is_named_by_a_program(name));
        }
        let one = Candidate {
            path: folder.path.join(OsStr::from_bytes(name)),
            modified: about.stx_mtime.tv_sec,
            size: about.stx_size,
        };
        found.push((kind, one));
    }
    let (count, by_programs) = frames;
    let are_frames = count >= FRAMES && by_programs * 10 >= count * 7;
    found.retain(|(kind, _)| !(are_frames && *kind == Kind::Picture));
    found.into_iter().map(|(_, one)| one).collect()
}

/// Whether a program gave this name: "frame-0042", "clip-000123", "3f9a1c0e-7b2d". Those of
/// cameras and phones ("img-1234") are of someone's photos.
fn is_named_by_a_program(name: &[u8]) -> bool {
    const CAMERAS: [&str; 11] = [
        "img",
        "dsc",
        "pxl",
        "mvimg",
        "vid",
        "gopr",
        "dji",
        "photo",
        "whatsapp",
        "screenshot",
        "signal",
    ];
    let stem = name
        .get(..extension_at(name).saturating_sub(1))
        .unwrap_or(name);
    let stem = String::from_utf8_lossy(stem).to_lowercase();
    if CAMERAS.iter().any(|camera| stem.starts_with(camera)) {
        return false;
    }
    let mut parts = stem.split(['-', '_']);
    let is_hex = |part: &str| part.len() >= 4 && part.bytes().all(|c| c.is_ascii_hexdigit());
    if parts
        .next()
        .is_some_and(|first| first.len() >= 8 && is_hex(first))
        && parts.all(is_hex)
    {
        return true;
    }
    // A few letters, perhaps a separator, three digits or more, and then only more numbers.
    let after = stem.trim_start_matches(|c: char| c.is_ascii_lowercase());
    if stem.len() - after.len() > 16 {
        return false;
    }
    let numbers = after.strip_prefix(['-', '_', '.', ' ']).unwrap_or(after);
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit());
    let mut parts = numbers.split(['-', '_', '.']);
    parts
        .next()
        .is_some_and(|first| first.len() >= 3 && is_number(first))
        && parts.all(is_number)
}

/// Whether a file of this kind can be read here at all.
pub(super) fn can_read(path: &Path, tools: &Tools) -> bool {
    kind(path) != Some(Kind::Pdf) || tools.have("pdftotext")
}

/// The text of a file: as it is, or a PDF's when `pdftotext` is there. `None` when there is none.
pub(super) fn text(path: &Path, tools: &Tools, cancel: &Cancel) -> Option<String> {
    if kind(path) == Some(Kind::Pdf) {
        let answer = tools
            .tool("pdftotext")
            .ok()?
            .args(["-q", "-enc", "UTF-8", "-l", PAGES])
            .arg(path)
            .arg("-")
            .confined(NOWHERE, Sockets::None)
            .timeout(PATIENCE)
            .cancel(cancel)
            .run()
            .ok()?;
        let mut text = String::from_utf8_lossy(&answer.or_complaint().ok()?).into_owned();
        text.truncate(text.floor_char_boundary(MOST_TEXT as usize));
        return Some(text);
    }
    let mut bytes = Vec::new();
    let file: File = maia_base::files::open_plain(path)?;
    file.take(MOST_TEXT + 1).read_to_end(&mut bytes).ok()?;
    let head = bytes.get(..8192).unwrap_or(&bytes);
    // It grew since it was found, or it is no text.
    if bytes.len() as u64 > MOST_TEXT || is_binary(head) {
        return None;
    }
    // A page that a program wrote has lines without end.
    let is_page =
        extension(path.file_name()?.as_bytes()).is_some_and(|text| text.starts_with("htm"));
    if is_page
        && head
            .split(|&byte| byte == b'\n')
            .any(|line| line.len() > 1000)
    {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Tree;

    #[test]
    fn frames_are_told_from_photos() {
        let is = |name: &str| is_named_by_a_program(name.as_bytes());
        for name in [
            "frame_0042.png",
            "clip-000123.jpg",
            "000017.png",
            "3f9a1c0e-7b2d-4c1a.webp",
            "out.0001.png",
            "shot 004.png",
        ] {
            assert!(is(name), "{name}");
        }
        for name in [
            "IMG_1234.jpg",
            "PXL_20260912_101500.jpg",
            "DSC0042.JPG",
            "Screenshot_2026-10-15.png",
            "wallhaven-lygxjl.png",
            "Akeno.png",
            "17.png",
            "beach day.png",
            "deadbeef cafe.png",
        ] {
            assert!(!is(name), "{name}");
        }
    }

    #[test]
    fn writing_and_someones_pictures_are_found() {
        let tree = Tree::new("meaning-files");
        for path in [
            "a.md",
            "sub/B.TXT",
            "sub/paper.pdf",
            "main.rs",
            "LICENSE.txt",
            "lib.min.html",
            ".hidden/x.md",
            ".x.md",
            "node_modules/x.md",
            "vendor/x.md",
            "icons/read.me.md",
        ] {
            tree.file(path, "x");
        }
        tree.file("empty.md", "");
        tree.file("big.md", vec![b'x'; MOST_TEXT as usize + 1]);
        tree.link("a.md", "link.md");
        let picture = vec![0; LEAST_PICTURE as usize];
        tree.file("IMG_1.jpg", &picture);
        tree.file("tiny.png", "x");
        tree.file("icons/app.png", &picture);
        for n in 0..45 {
            tree.file(&format!("clip/frame_{n:04}.png"), &picture);
        }
        tree.file("clip/notes.txt", "x");
        tree.written("a.md", 5_000_000_000);
        let names = |pictures: bool| {
            let folders = [
                tree.path("sub"),
                tree.root().to_path_buf(),
                tree.path("not there"),
            ];
            let found = find(&folders, pictures, &Cancel::new());
            assert_eq!(found[0].path, tree.path("a.md"), "the newest first");
            let mut names: Vec<String> = found
                .iter()
                .map(|one| {
                    one.path
                        .strip_prefix(tree.root())
                        .unwrap()
                        .display()
                        .to_string()
                })
                .collect();
            names.sort();
            names
        };
        let writing = [
            "a.md",
            "clip/notes.txt",
            "icons/read.me.md",
            "sub/B.TXT",
            "sub/paper.pdf",
        ];
        assert_eq!(names(false), writing);
        let mut all = writing.to_vec();
        all.insert(0, "IMG_1.jpg");
        assert_eq!(names(true), all);
    }

    #[test]
    fn a_file_gives_its_text() {
        let tree = Tree::new("meaning-text");
        tree.program("bin/pdftotext", "echo \"$@\"");
        let tools = Tools::stand_ins(&tree.path("bin"));
        let read = |path: &Path| text(path, &tools, &Cancel::new());
        let pdf = tree.file("-x.pdf", "%PDF");
        assert_eq!(
            read(&pdf).unwrap(),
            format!("-q -enc UTF-8 -l 60 {} -\n", pdf.display())
        );
        assert_eq!(
            read(&tree.file("a.txt", "caf\u{e9}")).as_deref(),
            Some("caf\u{e9}")
        );
        assert_eq!(read(&tree.file("b.txt", "a\0b")), None);
        assert_eq!(read(&tree.file("c.html", "x".repeat(2000))), None);
        assert_eq!(read(&tree.path("none.txt")), None);
        assert_eq!(
            text(&pdf, &Tools::stand_ins(tree.root()), &Cancel::new()),
            None
        );
    }
}
