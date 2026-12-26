//! Which trash a file goes to. Things move there without being copied, so each disk has its own:
//! the one in the home folder for the disk that is on, and one at the top of every other.

use std::ffi::{OsStr, OsString};
use std::fs::DirBuilder;
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};

use maia_base::files::may_write;
use maia_base::folder::Folder;
use rustix::fs::{AtFlags, CWD, StatxFlags, statx};
use rustix::io::Errno;

use crate::place::Place;

/// One trash folder, open.
#[derive(Debug)]
pub(super) struct Bin {
    pub(super) path: PathBuf,
    /// Where the files go.
    pub(super) files: Place,
    pub(super) info: Folder,
    /// What the paths written in it start from: the top of its disk; none for the home one,
    /// which has them whole.
    pub(super) top: Option<PathBuf>,
}

/// Where an administrator sets up one for all, at the top of a disk.
pub(super) const SHARED: &str = ".Trash";

/// There can be no trash on that disk. Only this lets what is replaced be deleted instead.
pub(super) fn no_place(why: &io::Error) -> io::Error {
    let why = maia_base::say::error(why);
    io::Error::new(
        io::ErrorKind::Unsupported,
        format!("its disk can't have a trash ({why})"),
    )
}

/// There is a trash or could be one, and just now it takes nothing. What was to go there stays
/// where it is.
pub(super) fn out_of_order(why: &io::Error) -> io::Error {
    let why = maia_base::say::error(why);
    io::Error::other(format!("the trash of its disk can't be used ({why})"))
}

/// Whether a folder could not be made because this person can never make one there. A disk that
/// is full or fails is no such reason.
fn is_never(why: &io::Error) -> bool {
    why.kind() == io::ErrorKind::PermissionDenied
        || matches!(
            Errno::from_io_error(why),
            Some(Errno::ROFS | Errno::NOSYS | Errno::OPNOTSUPP)
        )
}

impl Bin {
    /// The trash in the home folder, made when it is missing.
    pub(super) fn home(path: &Path) -> io::Result<Self> {
        if let Some(above) = path.parent() {
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(above)?;
        }
        match DirBuilder::new().mode(0o700).create(path) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
        // Whoever keeps the home trash on another disk by a link means it.
        Self::open(&Folder::hold(path)?, path.to_path_buf(), None)
    }

    /// The trash of the disk whose highest folder is `top`, made when it is missing.
    pub(super) fn on_disk(top: &Path, user: u32) -> io::Result<Self> {
        let folder = Folder::hold(top)?;
        let own = OsString::from(user.to_string());
        if let Ok(all) = for_all(&folder)
            && make(&all, &own).is_ok()
            && let Ok(ours) = trusted(&all, &own, user)
        {
            let path = top.join(SHARED).join(&own);
            if let Ok(bin) = Self::open(&ours, path, Some(top.to_path_buf())) {
                return Ok(bin);
            }
        }
        let name = OsString::from(format!(".Trash-{user}"));
        let made = make(&folder, &name);
        #[cfg(test)]
        let made = made.and_then(|()| crate::trash::tests::refuse(top));
        made.map_err(|error| match error {
            error if is_never(&error) => no_place(&error),
            error => out_of_order(&error),
        })?;
        trusted(&folder, &name, user)
            .and_then(|ours| Self::open(&ours, top.join(name), Some(top.to_path_buf())))
            .map_err(|error| out_of_order(&error))
    }

    /// Whether the disk whose highest folder is `top` has no trash and lets nobody make one.
    pub(super) fn is_missing(top: &Path, user: u32) -> bool {
        let own = OsString::from(user.to_string());
        let there = [
            top.join(SHARED).join(own),
            top.join(format!(".Trash-{user}")),
        ];
        !may_write(top)
            && !there
                .iter()
                .any(|path| Self::disk_there(path, user).is_ok())
    }

    /// The trash in the home folder, if it is there.
    pub(super) fn home_there(path: &Path) -> io::Result<Self> {
        Self::there(&Folder::hold(path)?, path.to_path_buf(), None)
    }

    /// The trash of another disk at `path`, if it is there. It is trusted no more than one that
    /// something is put into: whoever made the disk may have made it lead into our own folders,
    /// and what is emptied is deleted for good.
    pub(super) fn disk_there(path: &Path, user: u32) -> io::Result<Self> {
        let nowhere = || io::Error::from(io::ErrorKind::NotFound);
        let above = path.parent().ok_or_else(nowhere)?;
        let name = path.file_name().ok_or_else(nowhere)?;
        let (folder, top) = if name == OsStr::new(&format!(".Trash-{user}")) {
            (Folder::hold(above)?, above)
        } else if name == OsStr::new(&user.to_string()) && above.ends_with(SHARED) {
            let top = above.parent().ok_or_else(nowhere)?;
            (for_all(&Folder::hold(top)?)?, top)
        } else {
            return Err(nowhere());
        };
        let ours = trusted(&folder, name, user)?;
        Self::there(&ours, path.to_path_buf(), Some(top.to_path_buf()))
    }

    /// Whether its path still leads to it.
    pub(super) fn is_there(&self) -> bool {
        let there = Folder::open(&self.path.join("info"), true).and_then(|there| there.id());
        there.is_ok_and(|there| self.info.id().is_ok_and(|id| id == there))
    }

    fn open(folder: &Folder, path: PathBuf, top: Option<PathBuf>) -> io::Result<Self> {
        make(folder, OsStr::new("files"))?;
        make(folder, OsStr::new("info"))?;
        Self::there(folder, path, top)
    }

    fn there(folder: &Folder, path: PathBuf, top: Option<PathBuf>) -> io::Result<Self> {
        let part = |name: &str| folder.enter(OsStr::new(name));
        Ok(Self {
            files: Place::within(part("files")?, &path.join("files")),
            info: part("info")?,
            path,
            top,
        })
    }
}

fn make(folder: &Folder, name: &OsStr) -> io::Result<()> {
    match folder.new_folder(name) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        done => done,
    }
}

/// The folder on the disk open at `top` that an administrator set up for everybody's. It counts
/// only when nobody can take away or replace what others have in it, and never through a link.
fn for_all(top: &Folder) -> io::Result<Folder> {
    let all = top.enter(OsStr::new(SHARED))?;
    if all
        .about()?
        .rights
        .is_none_or(|rights| rights.mode & 0o1000 == 0)
    {
        return Err(io::Error::other("anyone could take from it"));
    }
    Ok(all)
}

/// Opens a trash in a folder others may write to. One that somebody else put there under our
/// name would hand them what we throw away.
fn trusted(folder: &Folder, name: &OsStr, user: u32) -> io::Result<Folder> {
    let open = folder.enter(name)?;
    let owner = open.about()?.rights.map(|rights| rights.user);
    // Disks without owners, such as FAT, may show everything as the administrator's.
    if owner == Some(user) || owner == Some(0) {
        Ok(open)
    } else {
        Err(io::Error::other("the trash there is someone else's"))
    }
}

/// The highest folder on the mount `path` is on.
pub(super) fn top_of(path: &Path) -> PathBuf {
    let mut top = path.parent().unwrap_or(path);
    let Some(mount) = mount_of(top) else {
        return top.to_path_buf();
    };
    while let Some(above) = top.parent()
        && mount_of(above) == Some(mount)
    {
        top = above;
    }
    top.to_path_buf()
}

/// Which mount the folder at `path` is on. A bind mount of a disk is another one, which a file
/// cannot be moved to; a subvolume is not. Kernels before 5.8 have only the device.
pub(super) fn mount_of(path: &Path) -> Option<u64> {
    let flags = AtFlags::NO_AUTOMOUNT;
    let about = statx(CWD, path, flags, StatxFlags::MNT_ID).ok()?;
    if about.stx_mask & StatxFlags::MNT_ID.bits() != 0 {
        return Some(about.stx_mnt_id);
    }
    std::fs::metadata(path).ok().map(|about| about.dev())
}
