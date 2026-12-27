//! Something in a folder, held by itself and not opened: that takes no rights, and no link is
//! followed. Nothing can be put in its place while it is worked on.

use std::ffi::OsStr;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};

use maia_base::folder::Folder;
use rustix::fs::{AtFlags, CWD, FileType, Gid, Mode, OFlags, Uid, chmodat, chownat, fstat, openat};

use crate::permissions::Rights;

#[derive(Debug)]
pub(crate) struct Held(OwnedFd);

impl Held {
    pub(crate) fn of(folder: &Folder, name: &OsStr) -> io::Result<Self> {
        let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        Ok(Self(openat(folder, name, flags, Mode::empty())?))
    }

    /// What it is, and its rights by now.
    pub(crate) fn look(&self) -> io::Result<(FileType, Rights)> {
        let about = fstat(&self.0)?;
        let rights = [about.st_mode & 0o7777, about.st_uid, about.st_gid];
        Ok((FileType::from_raw_mode(about.st_mode), rights))
    }

    /// Whether it is a folder where another disk begins.
    pub(crate) fn is_mounted(&self) -> bool {
        Folder::is_mounted_at(&self.0)
    }

    /// The folder that it is, whatever its name leads to by now.
    pub(crate) fn enter(&self) -> io::Result<Folder> {
        Folder::of(&self.0)
    }

    pub(crate) fn give(&self, owner: Option<u32>, group: Option<u32>) -> io::Result<()> {
        let (owner, group) = (owner.map(Uid::from_raw), group.map(Gid::from_raw));
        Ok(chownat(&self.0, "", owner, group, AtFlags::EMPTY_PATH)?)
    }

    pub(crate) fn set_mode(&self, mode: u32) -> io::Result<()> {
        let path = format!("/proc/self/fd/{}", self.0.as_raw_fd());
        let mode = Mode::from_raw_mode(mode);
        Ok(chmodat(CWD, path, mode, AtFlags::empty())?)
    }
}
