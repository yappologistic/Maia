//! The notes that the Recycle Bin has beside each thing: `$IABCDEF.txt` says where `$RABCDEF.txt`
//! was, and when it went.
#![expect(
    clippy::unused_self,
    reason = "nothing is kept here, while on macOS the notes are ours"
)]

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use maia_base::files::read_start;
use maia_base::folder::Folder;
use maia_base::names::from_bytes;
use maia_base::own::trash;

use crate::trash::Item;

/// The largest one read: the longest path there is, and a few numbers.
const LARGEST: u64 = 80 << 10;
/// The version of a note with a path of any length.
const VERSION: u64 = 2;
/// Where the path is in a note of the first version, and in one of the second, where its length
/// comes before it.
const OLD_PATH: usize = 24;
const PATH: usize = 28;
/// The steps in a second of a moment here,
const STEPS: i64 = 10_000_000;
/// which counts from the year 1601, so many seconds before 1970.
const TO_1970: i64 = 11_644_473_600;

/// The system's own notes: nothing is kept here.
#[derive(Clone, Debug)]
pub(in crate::sys) struct Notes;

impl Notes {
    pub(in crate::sys) fn system() -> Self {
        Self
    }

    /// Those of a trash that is a folder of a test.
    pub(in crate::sys) fn beside(_: &Path) -> Self {
        Self
    }

    /// What Explorer shows as the Recycle Bin.
    pub(in crate::sys) fn front(&self) -> PathBuf {
        trash::FRONT.into()
    }

    /// Whether what stands for all bins can be listed by reading each: the system gives things names
    /// of its own, and each disk a folder.
    pub(in crate::sys) const GATHERS: bool = true;

    /// Whether `folder` is the bin of one person on a disk.
    pub(in crate::sys) fn are_on(&self, folder: &Path) -> bool {
        let all = folder.parent().and_then(Path::file_name);
        all.is_some_and(|name| name.eq_ignore_ascii_case("$Recycle.Bin"))
    }

    /// Where the system keeps what this person threw away.
    pub(in crate::sys) fn folders(&self) -> Vec<PathBuf> {
        trash::folders()
    }

    /// What is in the trash folder at `folder`.
    pub(in crate::sys) fn list_in(&self, folder: &Path) -> Vec<Item> {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        let one = |entry: fs::DirEntry| {
            let file = folder.join(other(&entry.file_name(), b"$I", b"$R")?);
            file.symlink_metadata().ok()?;
            read(&entry.path(), file)
        };
        entries.filter_map(one).collect()
    }

    /// Notes `item`, unless the system did.
    pub(in crate::sys) fn add(&self, item: &Item, is_noted: bool) -> io::Result<()> {
        if is_noted {
            return Ok(());
        }
        fs::write(note_of(&item.file)?, write(item))
    }

    /// What is in the trash at `file`, by its note.
    pub(in crate::sys) fn on(&self, file: &Path) -> Option<Item> {
        read(&note_of(file).ok()?, file.to_owned())
    }

    /// Takes away the note of `name` in the trash that is open.
    pub(in crate::sys) fn forget(&self, bin: &Folder, name: &OsStr) -> io::Result<()> {
        bin.remove_file(&other(name, b"$R", b"$I").ok_or(io::ErrorKind::NotFound)?)
    }
}

/// The name of something called `name` in the trash: its number and what kind of file it is.
pub(in crate::sys) fn name_in_bin(name: &OsStr, number: u32) -> OsString {
    let clock = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let clock = clock.map_or(0, |since| since.subsec_nanos());
    let mut own = OsString::from(format!("$R{:06X}", clock.wrapping_add(number) & 0xff_ffff));
    if let Some(kind) = Path::new(name).extension() {
        own.push(".");
        own.push(kind);
    }
    own
}

/// `name` with another beginning.
fn other(name: &OsStr, from: &[u8], to: &[u8]) -> Option<OsString> {
    let rest = name.as_encoded_bytes().strip_prefix(from)?;
    Some(from_bytes([to, rest].concat()))
}

/// Where the note of the thing at `file` is.
fn note_of(file: &Path) -> io::Result<PathBuf> {
    let name = file.file_name().and_then(|name| other(name, b"$R", b"$I"));
    Ok(file.with_file_name(name.ok_or(io::ErrorKind::NotFound)?))
}

/// What the note at `path` says of what is at `file`.
fn read(path: &Path, file: PathBuf) -> Option<Item> {
    let bytes = read_start(path, LARGEST)?;
    let number = |at: usize| {
        let bytes = bytes.get(at..at + 8)?;
        Some(u64::from_le_bytes(bytes.try_into().ok()?))
    };
    let start = match number(0)? {
        1 => OLD_PATH,
        VERSION => PATH,
        _ => return None,
    };
    let (letters, _) = bytes.get(start..)?.as_chunks();
    let letters = letters.iter().map(|&pair| u16::from_le_bytes(pair));
    let original: Vec<u16> = letters.take_while(|&letter| letter != 0).collect();
    let original = PathBuf::from(OsString::from_wide(&original));
    let deleted = i64::try_from(number(16)?).ok()?;
    let original = within_disk(&file, original)?;
    Some(Item {
        file,
        original,
        // Without one it is nothing old.
        deleted: (deleted != 0).then_some(deleted / STEPS - TO_1970),
    })
}

/// Where the thing at `file` in a bin was, by the `original` path of its note. A disk may come from
/// anywhere and have another letter by now, and what it says must not lead off it: that path is
/// looked for on the disk with the bin. `None` for one that leads through folders above, or has a part
/// that no name can be and that would be read as the beginning of another path.
fn within_disk(file: &Path, original: PathBuf) -> Option<PathBuf> {
    let is_plain = |part| match part {
        Component::ParentDir | Component::CurDir => false,
        Component::Normal(name) => !name.as_encoded_bytes().iter().any(|it| b":/".contains(it)),
        Component::Prefix(_) | Component::RootDir => true,
    };
    if !original.is_absolute() || !original.components().all(is_plain) {
        return None;
    }
    let bin = file.parent()?;
    // The bin of a test is a folder like any other.
    let Some(top) = Notes.are_on(bin).then(|| bin.parent()?.parent()).flatten() else {
        return Some(original);
    };
    if original.starts_with(top) || trash::is_of(bin, &original) {
        return Some(original);
    }
    let parts = original.components();
    let below = parts.filter(|part| matches!(part, Component::Normal(_)));
    Some(below.fold(top.to_owned(), |path, part| path.join(part)))
}

/// The bytes of a note on `item`.
fn write(item: &Item) -> Vec<u8> {
    let size = item.file.symlink_metadata().map_or(0, |about| about.len());
    let deleted = item.deleted.map_or(0, |at| (at + TO_1970) * STEPS);
    let path: Vec<u16> = item.original.as_os_str().encode_wide().chain([0]).collect();
    let mut note = Vec::with_capacity(PATH + path.len() * 2);
    note.extend(VERSION.to_le_bytes());
    note.extend(size.to_le_bytes());
    note.extend(deleted.to_le_bytes());
    note.extend((path.len() as u32).to_le_bytes());
    note.extend(path.into_iter().flat_map(u16::to_le_bytes));
    note
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stick from somebody else, or one that had another letter.
    #[test]
    fn a_note_does_not_lead_off_its_disk() {
        let bin = Path::new(r"Q:\$Recycle.Bin\S-1-5-21");
        let file = bin.join("$R1.txt");
        let is = |path: &str| within_disk(&file, path.into());
        assert_eq!(is(r"Q:\a\b.txt"), Some(r"Q:\a\b.txt".into()));
        assert_eq!(is(r"C:\Windows\b.txt"), Some(r"Q:\Windows\b.txt".into()));
        assert_eq!(is(r"\\server\share\b.txt"), Some(r"Q:\b.txt".into()));
        for odd in [
            r"Q:\a\..\..\b.txt",
            r"a\b.txt",
            r"\a\b.txt",
            "",
            r"X:\C:\Users\a",
            r"\\?\X\C:/Users/me/a",
            r"\\?\X\//evil/share/a",
            r"\\?\Q:\a/../../b.txt",
        ] {
            assert_eq!(is(odd), None, "{odd}");
        }
    }

    /// With the disk that is there. The address is one that is kept for documentation: nothing is
    /// there, and to look would take many seconds. No other test may have it, for Windows remembers
    /// for a while that nobody answered.
    #[test]
    fn nobody_is_asked_for_a_place_on_another_computer() {
        let here = std::env::temp_dir();
        let top = here.ancestors().last().unwrap();
        let file = top.join(r"$Recycle.Bin\S-1-5-21\$R1.txt");
        let began = std::time::Instant::now();
        for far in [
            r"\\198.51.100.1\share\b.txt",
            r"\\?\UNC\198.51.100.1\share\b.txt",
        ] {
            assert_eq!(within_disk(&file, far.into()), Some(top.join("b.txt")));
        }
        assert!(began.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn a_note_of_either_version_is_read() {
        let folder = std::env::temp_dir().join(format!("maia-notes-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("$R00000A.txt");
        let item = Item {
            file: file.clone(),
            original: "C:\\Users\\me\\caf\u{e9} \u{1f3b5}.txt".into(),
            deleted: Some(1_717_227_000),
        };
        fs::write(&file, "x").unwrap();
        Notes.add(&item, false).unwrap();
        assert_eq!(Notes.list_in(&folder), std::slice::from_ref(&item));
        let note = folder.join("$I00000A.txt");
        let mut old = fs::read(&note).unwrap();
        old.drain(OLD_PATH..PATH);
        old.resize(544, 0);
        old[0] = 1;
        fs::write(&note, &old).unwrap();
        assert_eq!(Notes.list_in(&folder), [item]);
        // A thing without a date is not one of the oldest.
        old[16..24].fill(0);
        fs::write(&note, &old).unwrap();
        assert_eq!(Notes.on(&file).unwrap().deleted, None);
        for bad in [&old[..20], &old[..24], &[], &[9; 60]] {
            fs::write(&note, bad).unwrap();
            assert_eq!(Notes.on(&file), None, "{bad:?}");
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
