//! One file put in the place of another, with all that is not its content taken over.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::say;
use rustix::fs::{
    AtFlags, Gid, Mode, OFlags, RenameFlags, Stat, Uid, XattrFlags, fchmod, fchown, fgetxattr,
    flistxattr, fsetxattr, fstat, fsync, linkat, open, openat, renameat, renameat_with, unlinkat,
};
use rustix::io::Errno;

use super::{Anyway, Doubt, Unsaved};
use crate::stamp::Stamp;

/// Bytes read of a file's attributes: their names, and the value of each. The kernel allows 64 KB,
/// which nothing that goes with a text comes near.
const ATTRIBUTES: usize = 64 << 10;

/// A new file, written and on the disk, that is not yet in its place.
pub(super) struct Replacement {
    folder: Arc<OwnedFd>,
    at: PathBuf,
    part: OsString,
    target: OsString,
    file: File,
    /// The part is still ours to take away.
    is_waiting: bool,
}

/// The old file, moved aside. It is deleted with this, unless it was taken elsewhere.
pub(super) struct Old {
    folder: Arc<OwnedFd>,
    at: PathBuf,
    name: OsString,
    target: OsString,
    is_to_go: bool,
}

impl Replacement {
    /// Writes `bytes` beside `target`, with the owner, permissions and attributes that has.
    pub(super) fn write(target: &Path, bytes: &[u8], anyway: Anyway) -> Result<Self, Unsaved> {
        let (at, name) = target
            .parent()
            .zip(target.file_name())
            .ok_or(io::ErrorKind::InvalidInput)
            .map_err(io::Error::from)?;
        let flags = OFlags::DIRECTORY | OFlags::CLOEXEC;
        let folder = Arc::new(open(at, flags, Mode::empty()).map_err(io::Error::from)?);
        // From a descriptor, so that all of it is of one file.
        let read = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let old = match openat(&folder, name, read, Mode::empty()) {
            Ok(old) => Some(old),
            Err(Errno::NOENT) => None,
            Err(error) => return Err(io::Error::from(error).into()),
        };
        let (part, file) = create_beside(&folder)?;
        let new = Self {
            folder,
            at: at.to_owned(),
            part,
            target: name.to_owned(),
            file,
            is_waiting: true,
        };
        if let Some(old) = old {
            let about = fstat(&old).map_err(io::Error::from)?;
            if anyway == Anyway::No && about.st_nlink > 1 {
                return Err(Unsaved::Ask(Doubt::OtherNames));
            }
            new.take_after(&old, &about, anyway)?;
        } else {
            // Gone meanwhile, and wanted all the same: a file as any other.
            fchmod(&new.file, Mode::from_raw_mode(0o644)).map_err(io::Error::from)?;
        }
        (&new.file).write_all(bytes)?;
        new.file.sync_all()?;
        Ok(new)
    }

    fn take_after(&self, old: &OwnedFd, about: &Stat, anyway: Anyway) -> Result<(), Unsaved> {
        let new = fstat(&self.file).map_err(io::Error::from)?;
        let mut mode = Mode::from_raw_mode(about.st_mode & 0o7777);
        let mut takes = Takes::All;
        if (new.st_uid, new.st_gid) != (about.st_uid, about.st_gid) {
            let owner = (new.st_uid != about.st_uid).then_some(Uid::from_raw(about.st_uid));
            let group = Some(Gid::from_raw(about.st_gid));
            if fchown(&self.file, owner, group).is_err() {
                if anyway == Anyway::No {
                    return Err(Unsaved::Ask(Doubt::Owner));
                }
                // What the old group was allowed is not given to another one, and nobody gets a
                // program that runs with the rights of someone else.
                mode &= Mode::from_raw_mode(0o707);
                takes = Takes::Tags;
            }
        }
        fchmod(&self.file, mode).map_err(io::Error::from)?;
        copy_attributes(old, &self.file, takes);
        Ok(())
    }

    pub(super) fn stamp(&self) -> io::Result<Stamp> {
        Stamp::of(&self.file)
    }

    /// Takes the place of the old file. Gives that, when there was one.
    pub(super) fn put_in_place(self) -> io::Result<Option<Old>> {
        self.put_by(&[Way::Swap, Way::Link, Way::Move])
    }

    /// The same by the first of `ways` that the file system knows.
    pub(super) fn put_by(mut self, ways: &[Way]) -> io::Result<Option<Old>> {
        let mut old = None;
        let mut failed = None;
        for way in ways {
            match self.set_aside(*way) {
                Ok(name) => old = Some(name),
                // There is none.
                Err(Errno::NOENT) => {}
                Err(error) => {
                    failed = Some(error);
                    continue;
                }
            }
            failed = None;
            break;
        }
        if let Some(error) = failed {
            return Err(error.into());
        }
        let (folder, target) = (&self.folder, &self.target);
        // After a swap, the part is in its place, and its name is that of the old one.
        if old.as_ref() != Some(&self.part)
            && let Err(error) = renameat(folder, &self.part, folder, target)
        {
            if let Some(old) = &old {
                // Back where it was. With two names, both are of it and stay; one goes then.
                renameat(folder, old, folder, target).map_err(|error| stuck(old, error))?;
                let _ = unlinkat(folder, old, AtFlags::empty());
            }
            return Err(error.into());
        }
        self.is_waiting = false;
        // So that a power cut does not undo it. The files themselves are whole either way.
        let _ = fsync(&self.folder);
        Ok(old.map(|name| Old {
            folder: Arc::clone(&self.folder),
            at: self.at.clone(),
            name,
            target: self.target.clone(),
            is_to_go: true,
        }))
    }

    /// Gives the old file another name, which it returns.
    fn set_aside(&self, way: Way) -> rustix::io::Result<OsString> {
        let (folder, part, target) = (&self.folder, &self.part, &self.target);
        let mut aside = part.clone();
        aside.push("-old");
        match way {
            Way::Swap => {
                renameat_with(folder, part, folder, target, RenameFlags::EXCHANGE)?;
                return Ok(part.clone());
            }
            Way::Link => linkat(folder, target, folder, &aside, AtFlags::empty())?,
            Way::Move => renameat(folder, target, folder, &aside)?,
        }
        Ok(aside)
    }
}

/// How the old file makes room for the new one.
#[derive(Clone, Copy, Debug)]
pub(super) enum Way {
    /// The two change places in one step.
    Swap,
    /// The old one gets a second name, and then loses the first to the new one.
    Link,
    /// The old one is moved, for a file system that knows neither, such as FAT. For a moment
    /// there is no file of its name.
    Move,
}

impl Drop for Replacement {
    fn drop(&mut self) {
        if self.is_waiting {
            let _ = unlinkat(&self.folder, &self.part, AtFlags::empty());
        }
    }
}

impl Old {
    /// Where it is now.
    pub(super) fn path(&self) -> PathBuf {
        self.at.join(&self.name)
    }

    pub(super) fn stamp(&self) -> io::Result<Stamp> {
        Stamp::at(&self.path())
    }

    /// Puts it where it was, in place of the new one, which goes. When that fails it stays where
    /// it is: somebody else wrote it, and has no other.
    pub(super) fn put_back(mut self) -> io::Result<()> {
        self.is_to_go = false;
        let (folder, name, target) = (&self.folder, &self.name, &self.target);
        if renameat_with(folder, name, folder, target, RenameFlags::EXCHANGE).is_ok() {
            // The new one has its name now.
            self.is_to_go = true;
            return Ok(());
        }
        renameat(folder, name, folder, target).map_err(|error| stuck(name, error))
    }
}

/// The old file could not go back to its place: its name, which is a hidden one, is said.
fn stuck(name: &OsStr, error: Errno) -> io::Error {
    let (name, error) = (name.to_string_lossy(), say::error(&io::Error::from(error)));
    io::Error::other(format!("{error}; the file that was there is now “{name}”"))
}

impl Drop for Old {
    fn drop(&mut self) {
        if self.is_to_go {
            // It is missing when it was taken to the trash.
            let _ = unlinkat(&self.folder, &self.name, AtFlags::empty());
        }
    }
}

/// A new, hidden file that only its owner can read until it has the permissions of
/// the old one.
fn create_beside(folder: &OwnedFd) -> io::Result<(OsString, File)> {
    let flags = OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mode = Mode::from_raw_mode(0o600);
    // The name may be as long as names can be already, so it is not made part of the new one.
    for number in 0..1000 {
        let part = OsString::from(format!(".maia-{}-{number}.part", std::process::id()));
        match openat(folder, &part, flags, mode) {
            Ok(file) => return Ok((part, file.into())),
            Err(Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Which attributes the new file gets.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Takes {
    /// Tags, access lists and labels.
    All,
    /// Only what programs and people wrote on it. An access list is about the owner and group,
    /// which are others now.
    Tags,
}

/// Takes over attributes. What the disk does not allow is left out: the text is what matters.
fn copy_attributes(from: &OwnedFd, to: &File, takes: Takes) {
    let mut names = vec![0_u8; ATTRIBUTES];
    let mut value = vec![0_u8; ATTRIBUTES];
    let Ok(length) = flistxattr(from, &mut names[..]) else {
        return;
    };
    let names = names.get(..length).unwrap_or_default();
    for name in names
        .split(|&byte| byte == 0)
        .filter(|name| !name.is_empty())
    {
        if takes == Takes::Tags && !name.starts_with(b"user.") {
            continue;
        }
        if let Ok(length) = fgetxattr(from, name, &mut value[..])
            && let Some(value) = value.get(..length)
        {
            let _ = fsetxattr(to, name, value, XattrFlags::empty());
        }
    }
}
