//! One file put in the place of another, with all that is not its content taken over. The system
//! has a call for that, which moves the rights, attributes and streams of the old one over.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use maia_base::files::{free_name, open_plain, rename_new, take_place};
use maia_base::folder::About;
use maia_base::{names, say};

use crate::edit::{Doubt, Unsaved};

/// A new file, written and on the disk, that is not yet in its place.
pub(crate) struct Replacement {
    part: PathBuf,
    target: PathBuf,
    /// The part is still ours to take away.
    is_waiting: bool,
}

/// The old file, moved aside. It is deleted with this, unless it was taken elsewhere.
pub(crate) struct Old {
    path: PathBuf,
    target: PathBuf,
    is_to_go: bool,
}

impl Replacement {
    /// Writes `bytes` beside `target`.
    pub(crate) fn write(target: &Path, bytes: &[u8], agreed: &[Doubt]) -> Result<Self, Unsaved> {
        if let Some(old) = open_plain(target) {
            if old.metadata()?.permissions().readonly() {
                return Err(Unsaved::ReadOnly);
            }
            if About::of(&old)?.links > 1 {
                Doubt::OtherNames.unless(agreed)?;
            }
        }
        let folder = target.parent().ok_or(io::ErrorKind::InvalidInput);
        let made = create_beside(folder.map_err(io::Error::from)?);
        let (part, mut file) = made.map_err(Unsaved::beside)?;
        let new = Self {
            part,
            target: target.to_owned(),
            is_waiting: true,
        };
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(new)
    }

    /// Takes the place of the old file. Gives that, when there was one.
    pub(crate) fn put_in_place(mut self) -> io::Result<Option<Old>> {
        if fs::symlink_metadata(&self.target).is_err() {
            rename_new(&self.part, &self.target)?;
            self.is_waiting = false;
            return Ok(None);
        }
        let path = name_aside(&self.target)?;
        take_place(&self.part, &self.target, &path)?;
        self.is_waiting = false;
        Ok(Some(Old {
            path,
            target: self.target.clone(),
            is_to_go: true,
        }))
    }
}

impl Drop for Replacement {
    fn drop(&mut self) {
        if self.is_waiting {
            let _ = fs::remove_file(&self.part);
        }
    }
}

impl Old {
    /// Where it is now.
    pub(crate) fn path(&self) -> PathBuf {
        self.path.clone()
    }

    /// Puts it where it was, in place of the new one, which goes. When that fails it stays where
    /// it is: somebody else wrote it, and has no other.
    pub(crate) fn put_back(mut self) -> io::Result<()> {
        self.is_to_go = false;
        let new = name_aside(&self.target)?;
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        take_place(&self.path, &self.target, &new).map_err(|error| {
            let error = say::error(&error);
            io::Error::other(format!("{error}; the file that was there is now “{name}”"))
        })?;
        let _ = fs::remove_file(new);
        Ok(())
    }
}

impl Drop for Old {
    fn drop(&mut self) {
        if self.is_to_go {
            // It is missing when it was taken to the Recycle Bin.
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// A free name for the old file. The Recycle Bin shows it, so it says whose old text it is.
fn name_aside(target: &Path) -> io::Result<PathBuf> {
    let known = target.parent().zip(target.file_name());
    let (folder, name) = known.ok_or(io::ErrorKind::InvalidInput)?;
    let name = name.as_encoded_bytes();
    let (stem, end) = name.split_at(names::number_at(name));
    let name = names::from_bytes([stem, b" (old)", end].concat());
    Ok(free_name(folder, &name))
}

fn create_beside(folder: &Path) -> io::Result<(PathBuf, File)> {
    for number in 0..1000 {
        let part = folder.join(format!(".maia-{}-{number}.part", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&part) {
            Ok(file) => return Ok((part, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Edit, Refused};
    use crate::testing::Folder;

    #[test]
    fn a_name_that_windows_would_change_is_not_taken_for_its_neighbour() {
        let folder = Folder::new();
        folder.file("notes", "the other");
        let dotted = folder.path().join("notes.");
        assert!(matches!(Edit::open(&dotted), Err(Refused::Unreadable(_))));
        // The system itself would open the neighbour here.
        assert!(open_plain(&dotted).is_none());
        let whole = PathBuf::from(format!(r"\\?\{}", dotted.display()));
        fs::write(&whole, "mine").unwrap();
        assert!(matches!(Edit::open(&dotted), Err(Refused::Unreadable(_))));
        let read = maia_base::files::read_start(&dotted, 9);
        assert_eq!(read.as_deref(), Some(&b"mine"[..]));
        fs::remove_file(whole).unwrap();
    }

    #[test]
    fn streams_go_along_and_a_file_not_to_be_written_is_left_alone() {
        let folder = Folder::new();
        let path = folder.file("a.txt", "one");
        // Where the system notes that a file came from another computer.
        let mark = folder.path().join("a.txt:Zone.Identifier");
        let has_streams = fs::write(&mark, "[ZoneTransfer]").is_ok();
        let new = Replacement::write(&path, b"two", &[]).unwrap();
        let old = new.put_in_place().unwrap().unwrap();
        assert_eq!(old.path(), folder.path().join("a (old).txt"));
        drop(old);
        assert_eq!(fs::read_to_string(&path).unwrap(), "two");
        if has_streams {
            assert_eq!(fs::read_to_string(&mark).unwrap(), "[ZoneTransfer]");
        }
        let free = fs::metadata(&path).unwrap().permissions();
        let mut fixed = free.clone();
        fixed.set_readonly(true);
        fs::set_permissions(&path, fixed).unwrap();
        let refused = Replacement::write(&path, b"three", &[]);
        assert!(matches!(refused, Err(Unsaved::ReadOnly)));
        fs::set_permissions(&path, free).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "two");
    }
}
