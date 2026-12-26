//! Our notes on what we put in the Trash. The system keeps none that a program may read, nor may
//! one read the names in the Trash, so what others threw away is not known.
//!
//! They are lines in a file: one is added for each thing, and those of things that left the Trash
//! count for nothing and are left out when the file is written anew.
#![expect(
    clippy::unused_self,
    reason = "what the system tells or needs nothing done for, it does not on Windows"
)]

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use maia_base::files::{private, private_folder, write_whole};
use maia_base::folder::{About, Folder};
use maia_base::names::from_bytes;
use maia_base::paths;
use maia_base::work::lock;
use serde::{Deserialize, Serialize};

use crate::trash::Item;

/// Longer than this, it is written anew.
const LONG: u64 = 4 << 20;
/// The notes that are kept then.
const MOST: usize = 20_000;

/// One line. The paths are bytes, as they need not be text.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Note {
    file: Vec<u8>,
    original: Vec<u8>,
    deleted: i64,
    /// The number of the file: another may have its name in the Trash later on.
    number: u128,
}

impl Note {
    fn file(&self) -> PathBuf {
        from_bytes(self.file.clone()).into()
    }

    /// What it is about, if that is still there.
    fn item(&self) -> Option<Item> {
        let file = self.file();
        (number_of(&file)? == self.number).then(|| Item {
            file,
            original: OsString::from_vec(self.original.clone()).into(),
            deleted: Some(self.deleted),
        })
    }
}

fn number_of(file: &Path) -> Option<u128> {
    let folder = Folder::hold(file.parent()?).ok()?;
    folder
        .look(file.file_name()?)
        .ok()
        .map(|about: About| about.id.number)
}

#[derive(Clone, Debug)]
pub(in crate::sys) struct Notes {
    path: PathBuf,
    known: Arc<Mutex<Known>>,
}

/// What was read, by where things are.
#[derive(Debug, Default)]
struct Known {
    notes: HashMap<Vec<u8>, Note>,
    /// As much of the file as that is.
    read: u64,
}

impl Notes {
    pub(in crate::sys) fn system() -> Self {
        Self::kept_at(paths::data_dir().join("trash.jsonl"))
    }

    /// Those of a trash that is a folder of a test, at `home`.
    pub(in crate::sys) fn beside(home: &Path) -> Self {
        Self::kept_at(home.with_extension("jsonl"))
    }

    fn kept_at(path: PathBuf) -> Self {
        Self {
            path,
            known: Arc::default(),
        }
    }

    /// What the Finder shows as the Trash.
    pub(in crate::sys) fn front(&self) -> PathBuf {
        paths::home().join(".Trash")
    }

    /// Whether `folder` is the trash of one person on another disk.
    pub(in crate::sys) fn are_on(&self, folder: &Path) -> bool {
        folder.parent().is_some_and(|all| all.ends_with(".Trashes"))
    }

    /// The folders with what we threw away.
    pub(in crate::sys) fn folders(&self) -> Vec<PathBuf> {
        let mut folders = Vec::new();
        for note in lock(&self.fresh()).notes.values() {
            let file = note.file();
            if let Some(folder) = file.parent()
                && !folders.iter().any(|known| known == folder)
            {
                folders.push(folder.to_owned());
            }
        }
        folders.sort_unstable();
        folders
    }

    /// What is in the trash folder at `folder`.
    pub(in crate::sys) fn list_in(&self, folder: &Path) -> Vec<Item> {
        let within = |note: &&Note| note.file().parent() == Some(folder);
        let known = self.fresh();
        let known = lock(&known);
        let notes = known.notes.values().filter(within);
        notes.filter_map(Note::item).collect()
    }

    /// Notes `item`, which the system never does for us.
    pub(in crate::sys) fn add(&self, item: &Item, _is_noted: bool) -> io::Result<()> {
        let bytes = |path: &Path| path.as_os_str().as_encoded_bytes().to_vec();
        let note = Note {
            file: bytes(&item.file),
            original: bytes(&item.original),
            deleted: item.deleted.unwrap_or(0),
            number: number_of(&item.file).ok_or(io::ErrorKind::NotFound)?,
        };
        if let Some(folder) = self.path.parent() {
            private_folder(folder)?;
        }
        let mut options = OpenOptions::new();
        private(&mut options).create(true).append(true);
        let mut file = options.open(&self.path)?;
        // In one go, as another window may be doing the same.
        file.write_all(&line(&note)?)?;
        if file.metadata()?.len() > LONG {
            self.shorten()?;
        }
        Ok(())
    }

    /// Whether what is in the trash at `file` was put there by us.
    pub(in crate::sys) fn has(&self, file: &Path) -> bool {
        let known = self.fresh();
        let known = lock(&known);
        let note = known.notes.get(file.as_os_str().as_encoded_bytes());
        note.is_some_and(|note| note.item().is_some())
    }

    /// A note on what is no longer there counts for nothing.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "elsewhere a file goes, which can fail"
    )]
    pub(in crate::sys) fn forget(&self, _: &Folder, _: &OsStr) -> io::Result<()> {
        Ok(())
    }

    /// Reads what was added since it was read last.
    fn fresh(&self) -> Arc<Mutex<Known>> {
        let mut known = lock(&self.known);
        let mut read = || {
            let mut file = fs::File::open(&self.path)?;
            let long = file.metadata()?.len();
            if long < known.read {
                *known = Known::default();
            }
            file.seek(SeekFrom::Start(known.read))?;
            let mut text = Vec::new();
            file.take(long - known.read).read_to_end(&mut text)?;
            // One that is not whole is still being written.
            let whole = text
                .iter()
                .rposition(|&byte| byte == b'\n')
                .map_or(0, |at| at + 1);
            text.truncate(whole);
            known.read += whole as u64;
            for line in text.split(|&byte| byte == b'\n') {
                if let Ok(note) = serde_json::from_slice::<Note>(line) {
                    known.notes.insert(note.file.clone(), note);
                }
            }
            io::Result::Ok(())
        };
        if read().is_err() {
            *known = Known::default();
        }
        Arc::clone(&self.known)
    }

    /// Writes only the notes on what is still there, the newest of them.
    fn shorten(&self) -> io::Result<()> {
        let known = self.fresh();
        let mut known = lock(&known);
        let mut notes: Vec<Note> = known.notes.values().cloned().collect();
        notes.retain(|note| note.item().is_some());
        notes.sort_unstable_by_key(|note| std::cmp::Reverse(note.deleted));
        notes.truncate(MOST);
        let lines: io::Result<Vec<_>> = notes.iter().map(line).collect();
        write_whole(&self.path, &lines?.concat())?;
        *known = Known::default();
        Ok(())
    }
}

fn line(note: &Note) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(note)?;
    line.push(b'\n');
    Ok(line)
}

/// The name of something called `name` in the trash: its own, with a number when that is taken.
pub(in crate::sys) fn name_in_bin(name: &OsStr, number: u32) -> OsString {
    let mut own = name.to_owned();
    if number > 1 {
        // It has to stay short enough, and is seen by nobody.
        own = OsString::from(format!("{number}"));
        if let Some(kind) = Path::new(name).extension() {
            own.push(".");
            own.push(kind);
        }
    }
    own
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_come_back_and_those_of_what_is_gone_do_not() {
        let folder = std::env::temp_dir().join(format!("maia-notes-{}", std::process::id()));
        fs::create_dir_all(folder.join("Trash")).unwrap();
        let folder = paths::real(&folder).unwrap();
        let bin = folder.join("Trash");
        let notes = Notes::beside(&bin);
        let items: Vec<Item> = (0..3)
            .map(|n| Item {
                file: bin.join(format!("{n}")),
                original: format!("/x/caf\u{e9} {n}").into(),
                deleted: Some(n),
            })
            .collect();
        for item in &items {
            fs::write(&item.file, "x").unwrap();
            notes.add(item, false).unwrap();
        }
        let listed = |notes: &Notes| {
            let mut listed = notes.list_in(&bin);
            listed.sort_by_key(|item| item.deleted);
            listed
        };
        assert_eq!(listed(&notes), items);
        assert_eq!(notes.folders(), std::slice::from_ref(&bin));
        fs::remove_file(&items[0].file).unwrap();
        // Another file under the old name is not the one that was meant.
        fs::write(bin.join("other"), "y").unwrap();
        fs::rename(bin.join("other"), &items[1].file).unwrap();
        assert!(!notes.has(&items[0].file) && !notes.has(&items[1].file));
        notes.shorten().unwrap();
        for notes in [notes.clone(), Notes::beside(&bin)] {
            assert_eq!(listed(&notes), items[2..]);
        }
        assert_eq!(fs::read_to_string(&notes.path).unwrap().lines().count(), 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
