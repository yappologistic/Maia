//! An open folder, and what is asked of one by its descriptor.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::SystemTime;

use rustix::fs::{
    AtFlags, CWD, FileType, Mode, OFlags, RenameFlags, Timespec, Timestamps, fchmod, fstat,
    futimens, mkdirat, openat, readlinkat, renameat_with, stat, statat, symlinkat, unlinkat,
    utimensat,
};
use rustix::io::Errno;

use super::super::system::attributes;
use super::super::system::folder::{self as system, LOOK};
use crate::folder::{About, Id, Kind, Medium};

/// An open folder.
#[derive(Debug)]
pub struct Folder(OwnedFd);

impl AsFd for Folder {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Folder {
    /// Opens the folder at `path` for reading. With `follow` off, a link in its last place is
    /// refused. Nothing is waited for, so a pipe in its place does no harm.
    pub fn open(path: &Path, follow: bool) -> io::Result<Self> {
        let path = if path.as_os_str().is_empty() {
            Path::new(".")
        } else {
            path
        };
        let flags = if follow {
            OFlags::empty()
        } else {
            OFlags::NOFOLLOW
        };
        opened(CWD, path, flags)
    }

    /// Opens for reading the folder that `held` was opened to hold on to.
    pub fn of(held: impl AsFd) -> io::Result<Self> {
        opened(held, Path::new("."), OFlags::NOFOLLOW)
    }

    /// Opens the folder at `path`, links followed, to change what is in it. Until it is closed
    /// this very folder is worked in, whatever becomes of its path.
    pub fn hold(path: &Path) -> io::Result<Self> {
        match (Self::open(path, true), system::WITHOUT_READING) {
            // That may be allowed where reading its names is not.
            (Err(error), Some(flags)) if error.kind() == io::ErrorKind::PermissionDenied => {
                opened(CWD, path, flags).map_err(|_| error)
            }
            (done, _) => done,
        }
    }

    /// Opens the folder `name` in this one, for the same. A link is refused.
    pub fn enter(&self, name: &OsStr) -> io::Result<Self> {
        opened(self, Path::new(name), OFlags::NOFOLLOW)
    }

    /// Which folder it is.
    pub fn id(&self) -> io::Result<Id> {
        system::id(self.as_fd())
    }

    /// What is known of it.
    pub fn about(&self) -> io::Result<About> {
        Ok(system::from_stat(&fstat(self)?))
    }

    /// Whether another disk begins here.
    pub fn is_mounted(&self) -> bool {
        system::is_mounted(self.as_fd())
    }

    /// Whether it is marked as one not to show, whatever it is called.
    pub fn is_hidden(&self) -> bool {
        system::is_hidden(self.as_fd())
    }

    /// Whether reading it has a service on the network bring what is in it.
    pub fn is_away(&self) -> bool {
        system::is_away(self.as_fd())
    }

    /// What its disk is.
    pub fn medium(&self) -> io::Result<Medium> {
        system::medium_of(self.as_fd())
    }

    /// What `name` in it is.
    pub fn look(&self, name: &OsStr) -> io::Result<About> {
        Ok(system::from_stat(&statat(self, name, LOOK)?))
    }

    /// What `name` in it leads to, when that is a link.
    pub fn target(&self, name: &OsStr) -> io::Result<About> {
        Ok(system::from_stat(&statat(self, name, AtFlags::empty())?))
    }

    /// The length of `name` in it and what it is, where that is all there is to know.
    pub fn size(&self, name: &OsStr) -> io::Result<(u64, Kind)> {
        system::size(self.as_fd(), name)
    }

    /// Opens the file `name` for reading. A link is refused, and nothing is waited for: a pipe
    /// may have taken its place.
    pub fn file(&self, name: &OsStr) -> io::Result<File> {
        let flags = OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NOCTTY;
        let flags = flags | OFlags::RDONLY | OFlags::NONBLOCK;
        Ok(openat(self, name, flags, Mode::empty())?.into())
    }

    /// The same, but not when its bytes are with a service on the network and would have to come
    /// first.
    pub fn file_here(&self, name: &OsStr) -> io::Result<File> {
        let file = self.file(name)?;
        if system::is_away(file.as_fd()) {
            return Err(io::Error::other("it is kept elsewhere"));
        }
        Ok(file)
    }

    /// The same, where nobody is to write to it before it is closed. This system keeps nobody
    /// from that: a change shows in the times.
    pub fn file_at_rest(&self, name: &OsStr) -> io::Result<File> {
        self.file(name)
    }

    /// What `name` in it is, for whoever takes it away on the strength of that. Nothing has to be
    /// held here for the times to be right.
    pub fn look_and_hold(&self, name: &OsStr) -> io::Result<(About, Option<File>)> {
        Ok((self.look(name)?, None))
    }

    /// Makes the file `name` and opens it for writing, never one that is there.
    pub fn new_file(&self, name: &OsStr) -> io::Result<File> {
        self.made(name, OFlags::RDWR, 0o666)
    }

    /// The same, open to its owner alone until it gets other rights.
    pub fn new_private_file(&self, name: &OsStr) -> io::Result<File> {
        self.made(name, OFlags::WRONLY, 0o600)
    }

    fn made(&self, name: &OsStr, access: OFlags, mode: u32) -> io::Result<File> {
        let flags = access | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW;
        let flags = flags | OFlags::CLOEXEC | OFlags::NOCTTY;
        Ok(openat(self, name, flags, Mode::from_raw_mode(mode as _))?.into())
    }

    /// Makes the folder `name`, open to its owner alone.
    pub fn new_folder(&self, name: &OsStr) -> io::Result<()> {
        Ok(mkdirat(self, name, Mode::from_raw_mode(0o700))?)
    }

    /// Takes the file or link `name` away; a link goes itself.
    pub fn remove_file(&self, name: &OsStr) -> io::Result<()> {
        Ok(unlinkat(self, name, AtFlags::empty())?)
    }

    /// Takes the empty folder `name` away.
    pub fn remove_folder(&self, name: &OsStr) -> io::Result<()> {
        Ok(unlinkat(self, name, AtFlags::REMOVEDIR)?)
    }

    /// Lets its owner change what is in it, for one that is ours and was made to be read only.
    pub fn unlock(&self) -> io::Result<()> {
        Ok(fchmod(self, Mode::from_raw_mode(0o700))?)
    }

    /// Moves `name` to `to_name` in `to`, if nothing is there. The kernel looks and moves in one
    /// step; a file system that cannot gets the look, then the move.
    pub fn rename_new(&self, name: &OsStr, to: &Self, to_name: &OsStr) -> io::Result<()> {
        match renameat_with(self, name, to, to_name, RenameFlags::NOREPLACE) {
            Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
                // What cannot be told counts as taken.
                match to.look(to_name) {
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    _ => return Err(io::ErrorKind::AlreadyExists.into()),
                }
                // Asked again without the condition, so that a real "invalid", such as a folder
                // moved into itself, is still said.
                Ok(renameat_with(
                    self,
                    name,
                    to,
                    to_name,
                    RenameFlags::empty(),
                )?)
            }
            other => Ok(other?),
        }
    }

    /// Makes `name` a link to `target`.
    pub fn new_link(&self, name: &OsStr, target: &Path) -> io::Result<()> {
        Ok(symlinkat(target, self, name)?)
    }

    /// Makes `to_name` in `to` the link that `name` is, with its dates.
    pub fn copy_link(&self, name: &OsStr, to: &Self, to_name: &OsStr) -> io::Result<()> {
        let target = readlinkat(self, name, Vec::new())?;
        symlinkat(&*target, to, to_name)?;
        if let Ok(about) = self.look(name) {
            let _ = utimensat(to, to_name, &dates(&about), AtFlags::SYMLINK_NOFOLLOW);
        }
        Ok(())
    }

    /// Gives it what the disk keeps of `from` besides names, dates and rights. `moved` when it
    /// takes its place, and is no copy.
    pub fn copy_attributes(&self, from: &Self, moved: bool) {
        attributes::copy(from.as_fd(), self.as_fd(), moved);
    }

    /// Gives it the dates of another.
    pub fn set_dates(&self, of: &About) -> io::Result<()> {
        Ok(futimens(self, &dates(of))?)
    }

    /// Has all that was written to its disk reach it.
    pub fn flush(&self) -> io::Result<()> {
        system::flush(self.as_fd())
    }

    /// Swaps `name` with `to_name` in `to`, in one step. `Unsupported` when the file system
    /// cannot.
    pub fn swap(&self, name: &OsStr, to: &Self, to_name: &OsStr) -> io::Result<()> {
        match renameat_with(self, name, to, to_name, RenameFlags::EXCHANGE) {
            Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
                Err(io::ErrorKind::Unsupported.into())
            }
            other => Ok(other?),
        }
    }
}

fn dates(about: &About) -> Timestamps {
    let of = |at: SystemTime| {
        let (seconds, nanos) = match at.duration_since(SystemTime::UNIX_EPOCH) {
            Ok(since) => (since.as_secs().cast_signed(), since.subsec_nanos()),
            Err(before) => {
                let before = before.duration();
                let seconds = -before.as_secs().cast_signed();
                match before.subsec_nanos() {
                    0 => (seconds, 0),
                    // The fraction counts forwards also before 1970.
                    nanos => (seconds - 1, 1_000_000_000 - nanos),
                }
            }
        };
        Timespec {
            tv_sec: seconds,
            tv_nsec: nanos.into(),
        }
    };
    Timestamps {
        last_access: of(about.accessed),
        last_modification: of(about.modified),
    }
}

fn opened(from: impl AsFd, path: &Path, flags: OFlags) -> io::Result<Folder> {
    let flags = flags | OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NONBLOCK;
    Ok(Folder(openat(from, path, flags, Mode::empty())?))
}

pub(crate) fn about(file: &File) -> io::Result<About> {
    Ok(system::from_stat(&fstat(file)?))
}

pub(crate) fn about_at(path: &Path) -> io::Result<About> {
    Ok(system::from_stat(&stat(path)?))
}

pub(crate) fn id_of(file: &File) -> io::Result<Id> {
    system::id(file.as_fd())
}

/// The name that these bytes are. Every one is a name here.
pub(crate) fn name(bytes: &[u8]) -> &OsStr {
    OsStr::from_bytes(bytes)
}

pub(crate) fn kind(of: FileType) -> Kind {
    match of {
        FileType::RegularFile => Kind::File,
        FileType::Directory => Kind::Folder,
        FileType::Symlink => Kind::Link,
        FileType::Unknown => Kind::Unknown,
        _ => Kind::Special,
    }
}
