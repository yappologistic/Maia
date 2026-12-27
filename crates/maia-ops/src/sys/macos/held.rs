//! Something in a folder that is held open, by its name there. No link is followed, so what is
//! put in its place meanwhile is at most another thing of that folder.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::fd::{AsFd, OwnedFd};

use maia_base::folder::Folder;
use rustix::fs::{AtFlags, FileType, Gid, Mode, RawMode, Uid, chmodat, chownat, fstat, statat};

use crate::permissions::Rights;

#[derive(Debug)]
pub(crate) struct Held {
    folder: OwnedFd,
    name: OsString,
}

impl Held {
    pub(crate) fn of(folder: &Folder, name: &OsStr) -> io::Result<Self> {
        let held = Self {
            folder: folder.as_fd().try_clone_to_owned()?,
            name: name.to_owned(),
        };
        held.look().map(|_| held)
    }

    /// What it is, and its rights by now.
    pub(crate) fn look(&self) -> io::Result<(FileType, Rights)> {
        let about = statat(&self.folder, &self.name, AtFlags::SYMLINK_NOFOLLOW)?;
        let mode = u32::from(about.st_mode) & 0o7777;
        let rights = [mode, about.st_uid, about.st_gid];
        Ok((FileType::from_raw_mode(about.st_mode), rights))
    }

    /// Whether it is a folder where another disk begins.
    pub(crate) fn is_mounted(&self) -> bool {
        let above = fstat(&self.folder).map(|about| about.st_dev);
        let own = statat(&self.folder, &self.name, AtFlags::SYMLINK_NOFOLLOW);
        above != own.map(|about| about.st_dev)
    }

    /// The folder that it is.
    pub(crate) fn enter(&self) -> io::Result<Folder> {
        Folder::of(&self.folder)?.enter(&self.name)
    }

    pub(crate) fn give(&self, owner: Option<u32>, group: Option<u32>) -> io::Result<()> {
        let (owner, group) = (owner.map(Uid::from_raw), group.map(Gid::from_raw));
        let flags = AtFlags::SYMLINK_NOFOLLOW;
        Ok(chownat(&self.folder, &self.name, owner, group, flags)?)
    }

    pub(crate) fn set_mode(&self, mode: u32) -> io::Result<()> {
        let mode = Mode::from_raw_mode(mode as RawMode);
        let flags = AtFlags::SYMLINK_NOFOLLOW;
        Ok(chmodat(&self.folder, &self.name, mode, flags)?)
    }
}
