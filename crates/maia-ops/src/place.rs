//! A place for a file: the folder, held open, and the name in it. Whoever swaps a folder on the
//! way there for a link after it was opened changes nothing for us.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use maia_base::folder::{About, Folder, Id};
use maia_base::names::{PART, Unfit, from_bytes, text, unfit};

/// How much of a name its part keeps. A name has 255 bytes at most, and the rest is needed for
/// what tells parts apart.
const PART_KEEPS: usize = 200;

/// A folder, open, and a name in it. Clones share the folder, and so do all places made from one.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    folder: Arc<Folder>,
    folder_path: Arc<Path>,
    name: OsString,
    /// See [`settled`](Self::settled).
    settles: bool,
}

impl Place {
    /// The place `path` names. Its folder must be there; it need not be itself.
    pub(crate) fn new(path: &Path) -> io::Result<Self> {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            // `/`, or a path that ends in `..`.
            return Err(io::ErrorKind::InvalidInput.into());
        };
        Ok(Self {
            folder: Arc::new(Folder::hold(folder)?),
            folder_path: folder.into(),
            name: name.to_owned(),
            settles: false,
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
    pub(crate) fn within(folder: Folder, path: &Path) -> Self {
        Self {
            folder: Arc::new(folder),
            folder_path: path.into(),
            name: OsString::new(),
            settles: false,
        }
    }

    /// The places in the folder that is here. A link is not followed.
    pub(crate) fn enter(&self) -> io::Result<Self> {
        let folder = self.folder.enter(&self.name)?;
        Ok(Self::within(folder, &self.path()))
    }

    /// The place of `path`, sharing this one's folder when it is in it.
    pub(crate) fn near(&self, path: &Path) -> io::Result<Self> {
        match path.file_name() {
            Some(name) if path.parent() == Some(&*self.folder_path) => Ok(self.beside(name)),
            _ => Ok(Self {
                settles: self.settles,
                ..Self::new(path)?
            }),
        }
    }

    /// The place for what will be called `name` here once it is whole.
    pub(crate) fn part_for(&self, name: &OsStr) -> Self {
        self.beside(part_name(name))
    }

    /// The same place, where what moves away from it is on the disk under its new name before
    /// [`move_to`](Self::move_to) returns. That is for a copy whose original is deleted next; it
    /// takes long, which anything else that gets a name has no need of.
    pub(crate) fn settled(self) -> Self {
        Self {
            settles: true,
            ..self
        }
    }

    pub(crate) fn name(&self) -> &OsStr {
        &self.name
    }

    pub(crate) fn folder(&self) -> &Folder {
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
    pub(crate) fn look(&self) -> io::Result<About> {
        self.folder.look(&self.name)
    }

    /// Whether anything is there. What cannot be told counts as taken.
    pub(crate) fn taken(&self) -> bool {
        !matches!(self.look(), Err(error) if error.kind() == io::ErrorKind::NotFound)
    }

    /// Moves what is here to `to`, if nothing is there; what the computer needs stays. The kernel
    /// looks and moves in one step; a file system that cannot gets the look, then the move.
    pub(crate) fn move_to(&self, to: &Self) -> io::Result<()> {
        self.look()?.may_go()?;
        #[cfg(test)]
        maia_base::work::lock(&tests::MOVED).push((to.path(), self.settles));
        if self.settles {
            self.folder.rename_settled(&self.name, &to.folder, &to.name)
        } else {
            self.folder.rename_new(&self.name, &to.folder, &to.name)
        }
    }

    /// Swaps what is here with what is at `with`, in one step. `Unsupported` when the file
    /// system cannot.
    pub(crate) fn swap_with(&self, with: &Self) -> io::Result<()> {
        for at in [self, with] {
            at.look()?.may_go()?;
        }
        self.folder.swap(&self.name, &with.folder, &with.name)
    }

    /// Takes the file or link here away.
    pub(crate) fn unlink(&self) -> io::Result<()> {
        self.folder.remove_file(&self.name)
    }
}

/// `name` when it is one: one that has a `/` or leads elsewhere would leave the folder. Whether
/// something new may be called so is the folder's to say.
pub(crate) fn valid(name: &OsStr) -> io::Result<&OsStr> {
    if matches!(name.as_encoded_bytes(), b"" | b"." | b"..") {
        return Err(io::ErrorKind::InvalidFilename.into());
    }
    match unfit(name) {
        Some(why @ Unfit::Letter(_)) => Err(io::Error::new(io::ErrorKind::InvalidFilename, why)),
        _ => Ok(name),
    }
}

/// `name` as a disk that knows no case compares it: capital and small letters are the same, so are
/// both ways to write a letter on macOS, and dots and spaces at the end count for nothing. Close
/// to what each of them does.
pub(crate) fn folded(name: &OsStr) -> String {
    let name = text(name.as_encoded_bytes());
    let name = name.trim_end_matches(['.', ' ']);
    let large = name.chars().flat_map(char::to_uppercase);
    large.flat_map(char::to_lowercase).collect()
}

/// `path` with each name [`folded`]. Two that are the same then may still be two things: this tells
/// what could be one, for whoever loses nothing by taking them for one.
pub(crate) fn folded_path(path: &Path) -> PathBuf {
    path.iter().map(folded).collect()
}

/// Whether `path` is in what is at `folder`, by whatever spelling the disk takes for that one.
pub(crate) fn is_inside(path: &Path, folder: &Path) -> bool {
    let id = |at: &Path| Some(Place::new(at).ok()?.look().ok()?.id);
    let is_it = |above: &Path| {
        above == folder
            || folded_path(above) == folded_path(folder)
                && id(above).is_some_and(|above| id(folder) == Some(above))
    };
    path.ancestors().any(is_it)
}

/// Whether the disk that `path` is on, or would be, takes large and small letters for the same: a
/// folder on the way there is also found by the other ones.
pub(crate) fn has_no_case(path: &Path) -> bool {
    let id = |at: &Path| About::at(at).ok().map(|about| about.id);
    let Some(here) = path.ancestors().find_map(id) else {
        return false;
    };
    path.ancestors().any(|at| {
        let Some(name) = at.file_name().and_then(OsStr::to_str) else {
            return false;
        };
        let (large, small) = (name.to_uppercase(), name.to_lowercase());
        let other = if name == large { small } else { large };
        // A folder above may be on a disk of another kind.
        let is_here = |it: &Id| it.disk == here.disk;
        other != name
            && id(at)
                .filter(is_here)
                .is_some_and(|this| id(&at.with_file_name(other)) == Some(this))
    })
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
    let bytes = name.as_encoded_bytes();
    let mut part = b".".to_vec();
    part.extend_from_slice(start_of(bytes, PART_KEEPS));
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let us = US.get_or_init(std::process::id);
    part.extend_from_slice(format!(".{us:x}-{next:x}{PART}").as_bytes());
    from_bytes(part)
}

/// As much of the bytes of a name as `most`, and no half letter.
fn start_of(name: &[u8], most: usize) -> &[u8] {
    let is_inside = |at: usize| name.get(at).is_some_and(|byte| byte & 0xc0 == 0x80);
    let end = (0..=most.min(name.len())).rev().find(|&at| !is_inside(at));
    name.get(..end.unwrap_or(0)).unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use maia_base::names::{composed, is_part};

    use super::*;

    /// Every place that something moved to, and whether that was to be on the disk.
    pub(super) static MOVED: Mutex<Vec<(PathBuf, bool)>> = Mutex::new(Vec::new());

    /// Whether what moved to `path` last was to be on the disk by that name.
    pub(crate) fn was_settled(path: &Path) -> bool {
        let moved = maia_base::work::lock(&MOVED);
        let last = moved.iter().rfind(|(to, _)| to == path);
        last.unwrap_or_else(|| panic!("nothing came to {}", path.display()))
            .1
    }

    #[test]
    fn a_part_has_a_short_hidden_name_of_its_own() {
        let place = Place::new(&std::env::temp_dir().join("x")).unwrap();
        let long = OsString::from("\u{e9}".repeat(127));
        let (one, two) = (place.part_for(&long), place.part_for(&long));
        assert_ne!(one.name(), two.name());
        for part in [one, two] {
            let bytes = part.name().as_encoded_bytes();
            assert!(bytes.starts_with(".\u{e9}\u{e9}".as_bytes()) && is_part(bytes));
            assert!(bytes.len() < 250, "{}", bytes.len());
        }
    }

    #[test]
    fn names_that_a_disk_takes_for_one_are_alike() {
        let alike = |one: &str, other: &str| folded(one.as_ref()) == folded(other.as_ref());
        assert!(alike("\u{c9}t\u{e9}.txt", "\u{e9}T\u{c9}.txt. "));
        assert!(!alike("a", "b"));
        // An accent of its own, as the Finder and older disks write it.
        let is_one = alike("\u{e9}t\u{e9}", "e\u{301}te\u{301}");
        let is_one_here = *composed("e\u{301}".as_bytes()) == *"\u{e9}".as_bytes();
        assert_eq!(is_one, is_one_here);
    }
}
