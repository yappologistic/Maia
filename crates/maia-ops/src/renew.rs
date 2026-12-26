//! A file replaced by a changed copy of itself, which a program made anew: the old one goes to
//! the trash once the new one is whole and has all that is known about the old one beside its
//! content.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use maia_base::files::{copy_attributes, may_write, open_plain};
use maia_base::folder::About;
use serde::{Deserialize, Serialize};

use crate::job::state::State;
use crate::job::{Work, name_of};
use crate::landing::{self, Old};
use crate::place::Place;
use crate::remove;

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
        About::at(path).map(|about| Self::from(&about))
    }

    /// Whether both have the same in them. A new name changes a file, but not what is in it.
    fn has_text_of(&self, other: &Self) -> bool {
        (self.number, self.size, self.modified) == (other.number, other.size, other.modified)
    }
}

impl From<&About> for Version {
    fn from(about: &About) -> Self {
        let number = about.id.number;
        Self {
            modified: moment(about.modified),
            changed: moment(about.changed),
            size: about.size,
            // Some disks have numbers of twice the length.
            number: (number >> 64) as u64 ^ number as u64,
        }
    }
}

/// Seconds since 1970, and the billionths after them.
fn moment(at: SystemTime) -> (i64, i64) {
    let split = |far: std::time::Duration| (far.as_secs() as i64, i64::from(far.subsec_nanos()));
    match at.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(after) => split(after),
        Err(error) => match split(error.duration()) {
            (seconds, 0) => (-seconds, 0),
            (seconds, rest) => (-seconds - 1, 1_000_000_000 - rest),
        },
    }
}

/// A file about to be replaced.
#[derive(Debug)]
pub(crate) struct Renewal {
    old: fs::File,
    about: About,
    path: PathBuf,
    pub(crate) target: Place,
}

impl Renewal {
    /// What a link leads to is changed, and the link stays one.
    pub(crate) fn of(path: &Path) -> io::Result<Self> {
        let real = path.canonicalize()?;
        check(&real)?;
        let old = open_plain(&real).ok_or_else(|| io::Error::other("it can't be read"))?;
        Ok(Self {
            about: About::of(&old)?,
            old,
            target: Place::new(&real)?,
            path: real,
        })
    }

    /// Where the file is, links followed.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The length of the file as it was found.
    pub(crate) fn size(&self) -> u64 {
        self.about.size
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
        let written = Version::from(&About::of(&new)?);
        let old = if ours {
            self.finish_ours(part, work)
        } else {
            self.finish(part, work)
        }?;
        let made = About::of(&new).map(|about| Version::from(&about)).ok();
        Ok((old, made.filter(|made| made.has_text_of(&written))))
    }

    /// Readies the new version at `part`, unless the old one changed since it was read.
    fn settle(&self, part: &Place, state: &State) -> io::Result<()> {
        state.check()?;
        // Only somebody who may write to a file can have all of it reach the disk everywhere.
        let mut options = fs::OpenOptions::new();
        let new = options.read(true).write(true).open(part.path())?;
        // One that is read only would take none of them.
        copy_attributes(&self.old, &new, true);
        new.set_permissions(self.old.metadata()?.permissions())?;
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

fn check(path: &Path) -> io::Result<()> {
    let refused = |text: &str| {
        let text = format!("“{}” {text}", name_of(path));
        io::Error::new(io::ErrorKind::PermissionDenied, text)
    };
    let folder = path.parent().unwrap_or(Path::new("/"));
    if !may_write(folder) {
        return Err(refused("is in a folder you can't change"));
    }
    if !may_write(path) {
        return Err(refused("is read-only"));
    }
    Ok(())
}
