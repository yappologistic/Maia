//! A file replaced by a changed copy of itself, which a program made anew: the old one goes to
//! the trash once the new one is whole and has all that is known about the old one beside its
//! content.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use maia_base::files::open_plain;
use rustix::fs::{Access, access};
use serde::{Deserialize, Serialize};

use crate::job::state::State;
use crate::job::{Work, name_of};
use crate::landing::{self, Old};
use crate::place::Place;
use crate::remove;
use crate::sys::copying::copy_attributes;

/// What tells one version of a file from the next. One changed twice within a second is told
/// apart too. All of it is what the disk says, whose clock may be another than ours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    modified: (i64, i64),
    changed: (i64, i64),
    size: u64,
    number: u64,
}

impl Version {
    pub(crate) fn of(path: &Path) -> io::Result<Self> {
        fs::metadata(path).map(|about| Self::from(&about))
    }

    /// Whether both have the same in them. A new name changes a file, but not what is in it.
    fn has_text_of(&self, other: &Self) -> bool {
        (self.number, self.size, self.modified) == (other.number, other.size, other.modified)
    }
}

impl From<&fs::Metadata> for Version {
    fn from(about: &fs::Metadata) -> Self {
        Self {
            modified: (about.mtime(), about.mtime_nsec()),
            changed: (about.ctime(), about.ctime_nsec()),
            size: about.len(),
            number: about.ino(),
        }
    }
}

/// A file about to be replaced.
#[derive(Debug)]
pub(crate) struct Renewal {
    old: fs::File,
    about: fs::Metadata,
    path: PathBuf,
    pub(crate) target: Place,
}

impl Renewal {
    /// What a link leads to is changed, and the link stays one.
    pub(crate) fn of(path: &Path) -> io::Result<Self> {
        let real = path.canonicalize()?;
        may_write(&real)?;
        let old = open_plain(&real).ok_or_else(|| io::Error::other("it can't be read"))?;
        Ok(Self {
            about: old.metadata()?,
            old,
            target: Place::new(&real)?,
            path: real,
        })
    }

    /// Where the file is, links followed.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The file as it was found.
    pub(crate) fn about(&self) -> &fs::Metadata {
        &self.about
    }

    /// Which version of it that was.
    pub(crate) fn version(&self) -> Version {
        Version::from(&self.about)
    }

    /// Puts `part` in its place. The old one goes to the trash, or is forgotten when it is `ours`:
    /// one that we made a moment ago from another, which is there already. Says what became of
    /// it, and which version its place has now, if nobody wrote to that meanwhile.
    pub(crate) fn finish_as(
        &self,
        part: &Place,
        ours: bool,
        work: &Work<'_>,
    ) -> io::Result<(Old, Option<Version>)> {
        let new = fs::File::open(part.path())?;
        let written = Version::from(&new.metadata()?);
        let old = if ours {
            self.finish_ours(part, work)
        } else {
            self.finish(part, work)
        }?;
        let made = new.metadata().map(|about| Version::from(&about)).ok();
        Ok((old, made.filter(|made| made.has_text_of(&written))))
    }

    /// Readies the new version at `part`, unless the old one changed since it was read.
    fn settle(&self, part: &Place, state: &State) -> io::Result<()> {
        state.check()?;
        let new = fs::File::open(part.path())?;
        new.set_permissions(self.about.permissions())?;
        copy_attributes(&self.old, &new);
        state.settling();
        new.sync_data()?;
        if Version::of(&self.path)? != Version::from(&self.about) {
            return Err(io::Error::other(
                "it changed in the meantime, so it was left as it is",
            ));
        }
        Ok(())
    }

    /// Puts `part` in its place, and the old one in the trash.
    pub(crate) fn finish(&self, part: &Place, work: &Work<'_>) -> io::Result<Old> {
        self.settle(part, work.state)?;
        landing::replace(part, &self.target, work)
    }

    /// Puts `part` in its place and forgets the old one.
    fn finish_ours(&self, part: &Place, work: &Work<'_>) -> io::Result<Old> {
        self.settle(part, work.state)?;
        match part.swap_with(&self.target) {
            Ok(()) => remove::ours(part).map(|()| Old::Ours),
            Err(error) if error.kind() == io::ErrorKind::Unsupported => {
                landing::replace(part, &self.target, work)
            }
            Err(error) => Err(error),
        }
    }
}

fn may_write(path: &Path) -> io::Result<()> {
    let refused = |text: &str| {
        let text = format!("“{}” {text}", name_of(path));
        io::Error::new(io::ErrorKind::PermissionDenied, text)
    };
    let folder = path.parent().unwrap_or(Path::new("/"));
    access(folder, Access::WRITE_OK).map_err(|_| refused("is in a folder you can't change"))?;
    access(path, Access::WRITE_OK).map_err(|_| refused("is read-only"))
}
