use std::ffi::{OsStr, OsString};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use maia_base::work::Cancel;
use maia_fs::walk::{Names, open_folder};
use rustix::fs::{Access, AtFlags, CWD, FileType, StatxFlags, accessat, fstat, statx};

use super::Group;
use crate::builds::{self, Build, is_mount};
use crate::project::git_root;
use crate::rules::above;

/// Folders of build output listed at most: nobody chooses among more.
const MOST: usize = 10_000;

/// Things of one trash that are kept in mind at most. A trash with more is emptied in turns.
const MOST_THINGS: usize = 500_000;

/// What a tool downloaded and fetches again when it needs it.
struct Kept {
    /// Below the cache folder; else below the home folder.
    in_cache: bool,
    path: &'static str,
    name: &'static str,
}

const fn in_cache(path: &'static str, name: &'static str) -> Kept {
    Kept {
        in_cache: true,
        path,
        name,
    }
}

const fn in_home(path: &'static str, name: &'static str) -> Kept {
    Kept {
        in_cache: false,
        path,
        name,
    }
}

const CACHES: [Kept; 8] = [
    in_cache("pip", "pip downloads"),
    in_cache("yarn", "Yarn downloads"),
    in_cache("go-build", "Go build cache"),
    in_cache("paru/clone", "paru builds"),
    in_cache("yay", "yay builds"),
    in_home(".npm/_cacache", "npm downloads"),
    in_home(".cargo/registry/cache", "Cargo downloads"),
    in_home(".gradle/caches", "Gradle downloads"),
];

/// Where the things are that have a fixed place.
#[derive(Clone, Debug, Default)]
pub struct Places {
    /// The home folder.
    pub home: PathBuf,
    /// The folder for caches.
    pub cache: PathBuf,
    /// The trash folders of all disks, those with `files` and `info` in them.
    pub trashes: Vec<PathBuf>,
}

/// What a file is on its disk, whatever its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Identity {
    device: u64,
    inode: u64,
}

impl Identity {
    fn of(folder: impl AsFd) -> Option<Self> {
        let about = fstat(folder).ok()?;
        Some(Self {
            device: about.st_dev,
            inode: about.st_ino,
        })
    }
}

/// Something in the trash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thing {
    /// Its name in the trash's `files`.
    name: OsString,
    inode: u64,
    /// Whether there is a note of where it came from.
    noted: bool,
}

/// What was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// Build output or packages.
    Build {
        /// Which.
        build: Build,
        /// Whether it is surely nothing but that. `build` and `dist` are also names people give
        /// to folders they fill themselves, so one of those has to be ignored by its repository.
        certain: bool,
    },
    /// Downloads, and of which tool.
    Cache(&'static str),
    /// The thumbnails that file managers share.
    Thumbnails,
    /// A trash with what is in it.
    Trash(Vec<Thing>),
}

/// A folder that could go, or for a trash whose contents could.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The folder.
    pub path: PathBuf,
    /// What it is.
    pub what: What,
    identity: Identity,
}

impl Found {
    /// The kind it is listed under.
    pub fn group(&self) -> Group {
        match self.what {
            What::Build { build, .. } => build.into(),
            What::Cache(_) => Group::Caches,
            What::Thumbnails => Group::Thumbnails,
            What::Trash(_) => Group::Trash,
        }
    }

    pub(super) fn is_certain(&self) -> bool {
        !matches!(self.what, What::Build { certain: false, .. })
    }

    /// What to delete, looked at just now; empty when the folder is no longer the one found.
    pub(super) fn still_there(&self) -> Vec<PathBuf> {
        let Some(open) = real(&self.path)
            .filter(|open| Identity::of(open) == Some(self.identity) && !is_mount(open))
        else {
            return Vec::new();
        };
        match &self.what {
            What::Build { build, .. } if !builds::is_still(&self.path, *build) => Vec::new(),
            What::Trash(things) => self.things_still_there(&open, things),
            _ => vec![self.path.clone()],
        }
    }

    fn things_still_there(&self, trash: &OwnedFd, things: &[Thing]) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        let Ok(files) = open_folder(trash, Path::new("files"), false) else {
            return paths;
        };
        for thing in things {
            if inode(&files, &thing.name) != Some(thing.inode) {
                continue;
            }
            paths.push(self.path.join("files").join(&thing.name));
            if thing.noted {
                paths.push(self.path.join("info").join(note(&thing.name)));
            }
        }
        paths
    }
}

/// Opens a folder that is one itself, not a link to one.
fn real(path: &Path) -> Option<OwnedFd> {
    open_folder(CWD, path, false).ok()
}

fn inode(folder: impl AsFd, name: &OsStr) -> Option<u64> {
    let flags = AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT;
    let about = statx(folder, name, flags, StatxFlags::INO).ok()?;
    Some(about.stx_ino)
}

/// The name of the note that goes with something in the trash.
fn note(name: &OsStr) -> OsString {
    let mut name = name.to_os_string();
    name.push(".trashinfo");
    name
}

/// Whether this person may change what is in a folder.
fn may_change(folder: &Path) -> bool {
    accessat(CWD, folder, Access::WRITE_OK, AtFlags::EACCESS).is_ok()
}

/// Where the search for build output goes from `root`: to the home folder when that is below it,
/// because the rest of a system disk holds nobody's projects.
pub fn reach<'a>(root: &'a Path, home: &'a Path) -> &'a Path {
    if home.starts_with(root) { home } else { root }
}

/// Hands everything below `root` that could go to `found`: the trash, the thumbnails and the
/// downloads first, then build output, from several threads. Only what is on the disk of `root`
/// and in a folder this person may change, so never what the system installed.
pub fn find(root: &Path, places: &Places, cancel: &Cancel, found: impl Fn(Found) + Sync) {
    let Some(disk) = open_folder(CWD, root, true).ok().and_then(Identity::of) else {
        return;
    };
    // The folder, when it is one that can go.
    let on_disk = |path: &Path| {
        let open = real(path)?;
        let identity = Identity::of(&open)?;
        (identity.device == disk.device && !is_mount(&open)).then_some((open, identity))
    };
    let here = |path: &Path| {
        let above = path.parent()?;
        on_disk(path).filter(|_| path.starts_with(root) && may_change(above))
    };
    for trash in &places.trashes {
        if !trash.starts_with(root) || !may_change(trash) {
            continue;
        }
        if let Some((open, identity)) = on_disk(trash)
            && let things = things(&open)
            && !things.is_empty()
        {
            found(Found {
                path: trash.clone(),
                what: What::Trash(things),
                identity,
            });
        }
    }
    let thumbnails = (places.cache.join("thumbnails"), What::Thumbnails);
    let caches = CACHES.iter().map(|kept| {
        let above = if kept.in_cache {
            &places.cache
        } else {
            &places.home
        };
        (above.join(kept.path), What::Cache(kept.name))
    });
    let mut taken = places.trashes.clone();
    for (path, what) in std::iter::once(thumbnails).chain(caches) {
        if let Some((_, identity)) = here(&path) {
            found(Found {
                path: path.clone(),
                what,
                identity,
            });
        }
        taken.push(path);
    }
    let from = reach(root, &places.home);
    if on_disk(from).is_none() && from != root {
        return;
    }
    let count = AtomicUsize::new(0);
    builds::find(from, cancel, |one| {
        // What is in the trash or a cache is that, not somebody's project.
        if taken.iter().any(|taken| one.path.starts_with(taken)) {
            return;
        }
        if let Some((_, identity)) = here(&one.path)
            && count.fetch_add(1, Relaxed) < MOST
        {
            found(Found {
                what: What::Build {
                    build: one.build,
                    certain: one.build != Build::Output || is_ignored(&one.path, &places.home),
                },
                path: one.path,
                identity,
            });
        }
    });
}

/// Whether the repository a folder is in leaves it out.
fn is_ignored(path: &Path, home: &Path) -> bool {
    git_root(path, home)
        .is_some_and(|top| above(path, &top, None).ignores(path.as_os_str().as_bytes(), true))
}

/// What is in an open trash.
fn things(trash: &OwnedFd) -> Vec<Thing> {
    let read = |name: &str| {
        let open = open_folder(trash, Path::new(name), false).ok()?;
        let mut names = Names::default();
        names.read(&open).ok()?;
        Some((open, names))
    };
    let Some((files, names)) = read("files") else {
        return Vec::new();
    };
    let info = open_folder(trash, Path::new("info"), false).ok();
    let is_noted = |name: &OsStr| {
        let flags = AtFlags::SYMLINK_NOFOLLOW;
        info.as_ref().is_some_and(|info| {
            statx(info, note(name), flags, StatxFlags::TYPE).is_ok_and(|about| {
                FileType::from_raw_mode(about.stx_mode.into()) == FileType::RegularFile
            })
        })
    };
    let thing = |at: usize| {
        let name = OsStr::from_bytes(names.name(at));
        Some(Thing {
            name: name.to_owned(),
            inode: inode(&files, name)?,
            noted: is_noted(name),
        })
    };
    (0..names.len().min(MOST_THINGS))
        .filter_map(thing)
        .collect()
}
