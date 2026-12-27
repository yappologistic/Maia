//! Archives by their names, and paths that lead into one.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use maia_base::names::from_bytes;

/// What the names of archives end in.
const ENDINGS: [&[u8]; 28] = [
    b".zip",
    b".tar",
    b".tar.gz",
    b".tgz",
    b".tar.bz2",
    b".tbz2",
    b".tbz",
    b".tar.xz",
    b".txz",
    b".tar.zst",
    b".tzst",
    b".tar.lz",
    b".tar.lzma",
    b".7z",
    b".rar",
    b".iso",
    b".cpio",
    b".jar",
    b".apk",
    b".cbz",
    b".cbr",
    b".xpi",
    b".deb",
    b".rpm",
    b".gz",
    b".bz2",
    b".xz",
    b".zst",
];

/// A compression of one file.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Pressed {
    /// What the name of one ends in.
    pub(super) ending: &'static [u8],
    /// What its bytes start with.
    pub(super) start: &'static [u8],
    /// The program that makes and undoes it.
    pub(super) program: &'static str,
}

pub(super) const PRESSED: [Pressed; 4] = [
    Pressed {
        ending: b".gz",
        start: b"\x1f\x8b",
        program: "gzip",
    },
    Pressed {
        ending: b".bz2",
        start: b"BZh",
        program: "bzip2",
    },
    Pressed {
        ending: b".xz",
        start: b"\xfd7zXZ\0",
        program: "xz",
    },
    Pressed {
        ending: b".zst",
        start: b"\x28\xb5\x2f\xfd",
        program: "zstd",
    },
];

/// Whether `name` ends in `ending`, in any case, and has something before it.
pub(super) fn ends(name: &OsStr, ending: &[u8]) -> bool {
    let name = name.as_encoded_bytes();
    name.len()
        .checked_sub(ending.len())
        .filter(|&start| start > 0)
        .and_then(|start| name.get(start..))
        .is_some_and(|end| end.eq_ignore_ascii_case(ending))
}

pub(super) fn ends_in(name: &OsStr, endings: &[&[u8]]) -> bool {
    endings.iter().any(|ending| ends(name, ending))
}

/// Whether a file of this name is an archive that opens as a folder.
pub fn is_archive(name: impl AsRef<OsStr>) -> bool {
    ends_in(name.as_ref(), &ENDINGS)
}

/// A name without its archive ending: "photos" of "photos.tar.gz".
pub fn stem(name: &OsStr) -> OsString {
    let fitting = ENDINGS.iter().filter(|ending| ends(name, ending));
    let longest = fitting.map(|ending| ending.len()).max().unwrap_or(0);
    let mut bytes = name.as_encoded_bytes().to_vec();
    bytes.truncate(bytes.len() - longest);
    from_bytes(bytes)
}

/// Whether it is one compressed file ("notes.txt.gz"), which then holds a file named by its stem.
pub fn is_single(name: impl AsRef<OsStr>) -> bool {
    let name = name.as_ref();
    // The longest ending that fits is the whole of "tar.gz", or only the "gz".
    let ending = name.len() - stem(name).len();
    PRESSED
        .iter()
        .any(|it| ends(name, it.ending) && it.ending.len() == ending)
}

/// The archive a path leads into and the path inside it, which is empty for the archive itself.
/// It looks at the disk, so it is for paths that are not there as they stand.
pub fn split(path: &Path) -> Option<(PathBuf, PathBuf)> {
    path.ancestors().find_map(|archive| {
        let is_one = is_archive(archive.file_name()?) && archive.is_file();
        let inside = path.strip_prefix(archive).ok().filter(|_| is_one)?;
        Some((archive.to_path_buf(), inside.to_path_buf()))
    })
}

/// Paths that lead into archives, by archive. Others are left out.
pub fn group(paths: &[PathBuf]) -> BTreeMap<PathBuf, Vec<PathBuf>> {
    let mut groups: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for (archive, inside) in paths.iter().filter_map(|path| split(path)) {
        groups.entry(archive).or_default().push(inside);
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Fixture;

    #[test]
    fn archives_are_known_by_their_ending() {
        for name in [
            "a.zip",
            "A.ZIP",
            "b.tar.gz",
            "c.Tgz",
            "hello_1.0.deb",
            "x.json.zst",
        ] {
            assert!(is_archive(name), "{name}");
        }
        for name in [".zip", "a.txt", "zip", "a.zip.txt", ".tar.gz.d", ""] {
            assert!(!is_archive(name), "{name}");
        }
        for (name, expected) in [
            ("photos.tar.gz", "photos"),
            ("a.b.ZIP", "a.b"),
            ("notes.txt.gz", "notes.txt"),
            ("plain", "plain"),
        ] {
            assert_eq!(stem(OsStr::new(name)), expected);
        }
        let single = ["x.log.gz", "x.json.zst", "x.XZ"];
        assert!(single.iter().all(is_single));
        let several = ["x.tar.gz", "x.tar.zst", "x.tgz", "x.zip", "x.txt"];
        assert!(!several.iter().any(is_single));
    }

    #[test]
    fn a_path_into_an_archive_is_taken_apart() {
        let f = Fixture::new("split");
        let zip = f.write("a.zip", "PK");
        f.write("folder.zip/x", "");
        assert_eq!(
            split(&zip.join("in/b.txt")),
            Some((zip.clone(), "in/b.txt".into()))
        );
        assert_eq!(split(&zip), Some((zip.clone(), PathBuf::new())));
        assert_eq!(split(&f.path("folder.zip/x")), None);
        let paths = [zip.join("1"), f.path("no"), zip.join("2")];
        let groups = group(&paths);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[&zip], [PathBuf::from("1"), "2".into()]);
    }
}
