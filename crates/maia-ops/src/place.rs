//! A place for a file: the folder, held open, and the name in it. Whoever swaps a folder on the
//! way there for a link after it was opened changes nothing for us.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use maia_fs::walk::open_folder;
use rustix::fs::{AtFlags, CWD, RenameFlags, Stat, renameat_with, statat, unlinkat};
use rustix::io::Errno;

/// The end of the name of what is still being written.
pub(crate) const PART: &str = ".maia-part";
/// How much of a name its part keeps. A name has 255 bytes at most, and the rest is needed for
/// what tells parts apart.
const PART_KEEPS: usize = 200;

/// A folder, open, and a name in it. Clones share the folder.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    folder: Arc<OwnedFd>,
    folder_path: Arc<Path>,
    name: OsString,
}

impl Place {
    /// The place `path` names. Its folder must be there; it need not be itself.
    pub(crate) fn new(path: &Path) -> io::Result<Self> {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            // `/`, or a path that ends in `..`.
            return Err(io::ErrorKind::InvalidInput.into());
        };
        Ok(Self {
            folder: Arc::new(open_folder(CWD, folder, true)?),
            folder_path: folder.into(),
            name: name.to_owned(),
        })
    }

    /// The same folder with another name.
    pub(crate) fn beside(&self, name: impl Into<OsString>) -> Self {
        Self {
            name: name.into(),
            ..self.clone()
        }
    }

    /// The places in `folder`, which is open and at `path`; [`beside`](Self::beside) names them.
    pub(crate) fn within(folder: OwnedFd, path: &Path) -> Self {
        Self {
            folder: Arc::new(folder),
            folder_path: path.into(),
            name: OsString::new(),
        }
    }

    /// The places in the folder that is here. A link is not followed.
    pub(crate) fn enter(&self) -> io::Result<Self> {
        let folder = open_folder(&self.folder, Path::new(&self.name), false)?;
        Ok(Self::within(folder, &self.path()))
    }

    /// The place of `path`, sharing this one's folder when it is in it.
    pub(crate) fn near(&self, path: &Path) -> io::Result<Self> {
        match path.file_name() {
            Some(name) if path.parent() == Some(&*self.folder_path) => Ok(self.beside(name)),
            _ => Self::new(path),
        }
    }

    /// The place for what will be called `name` here once it is whole.
    pub(crate) fn part_for(&self, name: &OsStr) -> Self {
        self.beside(part_name(name))
    }

    pub(crate) fn name(&self) -> &OsStr {
        &self.name
    }

    pub(crate) fn folder(&self) -> &OwnedFd {
        &self.folder
    }

    pub(crate) fn folder_path(&self) -> &Path {
        &self.folder_path
    }

    /// Its path, for messages and for what takes no open folder.
    pub(crate) fn path(&self) -> PathBuf {
        self.folder_path.join(&self.name)
    }

    /// What is there; a link is a link.
    pub(crate) fn stat(&self) -> io::Result<Stat> {
        Ok(statat(
            &self.folder,
            &self.name,
            AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT,
        )?)
    }

    /// Whether anything is there. What cannot be told counts as taken.
    pub(crate) fn taken(&self) -> bool {
        !matches!(self.stat(), Err(error) if error.kind() == io::ErrorKind::NotFound)
    }

    /// Moves what is here to `to`, if nothing is there. The kernel looks and moves in one step;
    /// a file system that cannot gets the look, then the move.
    pub(crate) fn move_to(&self, to: &Self) -> io::Result<()> {
        match rename_with(self, to, RenameFlags::NOREPLACE) {
            Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
                if to.taken() {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                // Asked again without the condition, so that a real "invalid", such as a folder
                // moved into itself, is still said.
                Ok(rename_with(self, to, RenameFlags::empty())?)
            }
            other => Ok(other?),
        }
    }

    /// Swaps what is here with what is at `with`, in one step. `Unsupported` when the file
    /// system cannot.
    pub(crate) fn swap_with(&self, with: &Self) -> io::Result<()> {
        match rename_with(self, with, RenameFlags::EXCHANGE) {
            Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
                Err(io::ErrorKind::Unsupported.into())
            }
            other => Ok(other?),
        }
    }

    /// Takes the file or link here away.
    pub(crate) fn unlink(&self) -> io::Result<()> {
        Ok(unlinkat(&self.folder, &self.name, AtFlags::empty())?)
    }
}

/// `name` when it is one: one that has a `/` or leads elsewhere would leave the folder.
pub(crate) fn valid(name: &OsStr) -> io::Result<&OsStr> {
    let bytes = name.as_bytes();
    if bytes.is_empty()
        || matches!(bytes, b"." | b"..")
        || bytes.contains(&b'/')
        || bytes.contains(&0)
    {
        return Err(io::ErrorKind::InvalidFilename.into());
    }
    Ok(name)
}

/// `name` as a disk that knows no case compares it: capital and small letters are the same, and
/// dots and spaces at the end count for nothing. Close to what each of them does.
pub(crate) fn folded(name: &OsStr) -> String {
    let name = name.to_string_lossy();
    let name = name.trim_end_matches(['.', ' ']);
    let large = name.chars().flat_map(char::to_uppercase);
    large.flat_map(char::to_lowercase).collect()
}

/// Whether something is at `path` that has another name in its folder: the disk takes both for
/// one.
pub(crate) fn is_spelled_otherwise(path: &Path) -> bool {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    let has = |name: &OsStr| {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        entries.into_iter().any(|entry| entry.file_name() == name)
    };
    path.symlink_metadata().is_ok() && !has(name)
}

/// A hidden name for what will be called `name` once it is whole. No two are alike, so jobs at
/// work side by side do not meet.
pub(crate) fn part_name(name: &OsStr) -> OsString {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    static US: OnceLock<u32> = OnceLock::new();
    let bytes = name.as_bytes();
    let mut part = b".".to_vec();
    part.extend_from_slice(bytes.get(..PART_KEEPS).unwrap_or(bytes));
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let us = US.get_or_init(std::process::id);
    part.extend_from_slice(format!(".{us:x}-{next:x}{PART}").as_bytes());
    OsString::from_vec(part)
}

fn rename_with(from: &Place, to: &Place, flags: RenameFlags) -> rustix::io::Result<()> {
    renameat_with(
        from.folder.as_fd(),
        &from.name,
        to.folder.as_fd(),
        &to.name,
        flags,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_has_a_short_hidden_name_of_its_own() {
        let place = Place::new(&std::env::temp_dir().join("x")).unwrap();
        let long = OsString::from_vec(vec![0xff; 255]);
        let (one, two) = (place.part_for(&long), place.part_for(&long));
        assert_ne!(one.name(), two.name());
        for part in [one, two] {
            let bytes = part.name().as_bytes();
            assert!(bytes.starts_with(b".\xff\xff") && bytes.ends_with(PART.as_bytes()));
            assert!(bytes.len() < 250, "{}", bytes.len());
        }
    }
}
