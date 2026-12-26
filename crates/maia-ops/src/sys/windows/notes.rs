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
use std::path::{Path, PathBuf};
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

    /// What was thrown away at `original` at the moment `since` or later.
    pub(in crate::sys) fn find(&self, original: &Path, since: i64) -> Option<PathBuf> {
        let folders = self.folders();
        let all = folders.iter().flat_map(|folder| self.list_in(folder));
        // One second for the two ways to round.
        let of_it = all.filter(|item| item.original == original && item.deleted >= Some(since - 1));
        of_it.max_by_key(|item| item.deleted).map(|item| item.file)
    }

    /// Notes `item`, unless the system did.
    pub(in crate::sys) fn add(&self, item: &Item, is_noted: bool) -> io::Result<()> {
        if is_noted {
            return Ok(());
        }
        fs::write(note_of(&item.file)?, write(item))
    }

    /// Whether what is in the trash at `file` is there by its note.
    pub(in crate::sys) fn has(&self, file: &Path) -> bool {
        note_of(file).is_ok_and(|note| read(&note, file.to_owned()).is_some())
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
    original.is_absolute().then(|| Item {
        file,
        original,
        deleted: Some(deleted / STEPS - TO_1970),
    })
}

/// The bytes of a note on `item`.
fn write(item: &Item) -> Vec<u8> {
    let size = item.file.symlink_metadata().map_or(0, |about| about.len());
    let deleted = (item.deleted.unwrap_or(0) + TO_1970) * STEPS;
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
        for bad in [&old[..20], &old[..24], &[], &[9; 60]] {
            fs::write(&note, bad).unwrap();
            assert!(!Notes.has(&file), "{bad:?}");
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
