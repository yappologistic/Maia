//! What a person means by a path: the thing that was there when they were asked, and not whatever
//! has its name by the time a job comes to it.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::folder::{About, Folder, Id, Kind};

/// Which thing one is, as well as its disk can tell. Its number alone does not say it, as some disks
/// give that to the next file once it is free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Which {
    kind: Kind,
    id: Id,
    size: u64,
    modified: SystemTime,
    /// Only where that tells it from another with its number.
    created: Option<SystemTime>,
}

impl Which {
    fn at(path: &Path) -> io::Result<Self> {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let folder = Folder::hold(folder)?;
        let about: About = folder.look(name)?;
        // Told by another call on some systems.
        let created = || path.symlink_metadata().ok()?.created().ok();
        let created = about.created.or_else(created);
        Ok(Self {
            kind: about.kind,
            id: about.id,
            size: about.size,
            modified: about.modified,
            created: created.filter(|_| folder.tells_apart(name)),
        })
    }

    /// Whether both are one thing. It may have been written to, where the disk says when it was
    /// made; elsewhere nothing tells that from another with its number.
    fn is(&self, other: &Self) -> bool {
        let number = |it: &Self| (it.kind, it.id, it.created);
        let written = |it: &Self| (it.size, it.modified);
        number(self) == number(other) && (self.created.is_some() || written(self) == written(other))
    }
}

/// A path, and what was there when the person was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meant {
    path: PathBuf,
    /// Nothing when nobody could look.
    was: Option<Which>,
}

impl Meant {
    /// What is at `path` now. This looks at the disk, so it is for a worker.
    pub fn now(path: PathBuf) -> Self {
        let was = Which::at(&path).ok();
        Self { path, was }
    }

    /// The same of each of `paths`.
    pub fn all(paths: impl IntoIterator<Item = PathBuf>) -> Vec<Self> {
        paths.into_iter().map(Self::now).collect()
    }

    /// `path`, before anybody looked: nothing that can be seen there is meant.
    pub fn unseen(path: PathBuf) -> Self {
        Self { path, was: None }
    }

    /// The same path, and what is there now.
    #[must_use]
    pub fn again(self) -> Self {
        Self::now(self.path)
    }

    /// Where it was.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// An error when something else is there by now, or nothing. What cannot be looked at now
    /// either is for whoever does something with it to complain of.
    pub fn check(&self) -> io::Result<()> {
        self.check_at(&self.path)
    }

    /// The same for what is at `path`, where it may have been put meanwhile.
    pub fn check_at(&self, path: &Path) -> io::Result<()> {
        match (&self.was, Which::at(path)) {
            (Some(was), Ok(now)) if was.is(&now) => Ok(()),
            (Some(_), Err(error)) => Err(error),
            (None, Err(_)) => Ok(()),
            _ => Err(io::Error::other(
                "something else has this name now, so it was left alone",
            )),
        }
    }
}

impl AsRef<Path> for Meant {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn only_what_was_there_is_meant() {
        let at = std::env::temp_dir().join(format!("maia-meant-{}", std::process::id()));
        fs::create_dir_all(&at).unwrap();
        let file = at.join("a.txt");
        fs::write(&file, "one").unwrap();
        let meant = Meant::now(file.clone());
        meant.check().unwrap();
        let moved = at.join("b.txt");
        fs::rename(&file, &moved).unwrap();
        meant.check_at(&moved).unwrap();
        let gone = meant.check().unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
        // A new one, which may get the number of the one that is gone.
        fs::remove_file(&moved).unwrap();
        fs::write(&file, "another").unwrap();
        let other = meant.check().unwrap_err().to_string();
        assert!(other.starts_with("something else has this name"), "{other}");
        assert!(Meant::unseen(file).check().is_err());
        Meant::unseen(moved).check().unwrap();
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_number_counts_only_where_the_disk_says_when_it_was_made() {
        let was = Which::at(&std::env::current_exe().unwrap()).unwrap();
        let later = was.modified + std::time::Duration::from_secs(5);
        let made = Some(was.modified);
        let of = |number, modified, created| Which {
            id: Id { number, ..was.id },
            modified,
            created,
            ..was
        };
        assert!(of(1, was.modified, made).is(&of(1, later, made)));
        assert!(!of(1, was.modified, None).is(&of(1, later, None)));
        assert!(!of(1, was.modified, made).is(&of(1, was.modified, Some(later))));
        assert!(of(1, was.modified, None).is(&of(1, was.modified, None)));
        // Two files unpacked in one moment are alike in all but this.
        assert!(!of(1, was.modified, made).is(&of(2, was.modified, made)));
    }
}
