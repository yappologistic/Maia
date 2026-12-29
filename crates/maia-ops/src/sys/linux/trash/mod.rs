//! The trash as the freedesktop.org specification has it, which every program here keeps to.
//!
//! A file goes to the trash of its own disk (see [`Bins`]), so that throwing away a film is a
//! rename and not a copy.

mod bin;
mod info;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use maia_base::folder::{Folder, Names};
use maia_base::work::lock;
use maia_base::{mounts, paths, time};

use crate::place::{Place, valid};
use crate::trash::{Item, real as real_of};
use bin::{Bin, SHARED, mount_of, no_place, out_of_order, top_of};

/// How much of a name is kept in the trash: with a number and ".trashinfo" it has to fit in the
/// 255 bytes a name has. The whole name is in the `.trashinfo` file.
const NAME_KEEPS: usize = 220;
/// How many things are best put in at a time: each is moved for itself.
pub(crate) const AT_ONCE: usize = 1;
/// Numbers tried one after the other for a name that is taken. After that they are drawn from
/// the clock: the ten thousandth "New file" must not try ten thousand names.
const NUMBERS: u32 = 16;

#[derive(Clone, Debug)]
enum Disks {
    /// What is mounted, asked each time.
    Mounted,
    /// The highest folders of these alone.
    These(Arc<[PathBuf]>),
}

/// Every trash of one person. The one in the home folder takes what is on that disk. Any other disk
/// has its own at its top: `.Trash/<user number>` where an administrator set that up, else
/// `.Trash-<user number>`.
#[derive(Clone, Debug)]
pub(crate) struct Bins {
    home: PathBuf,
    disks: Disks,
    /// Those of them that can have none, in tests.
    barren: Arc<[PathBuf]>,
    user: u32,
    /// The bins used so far, by the mount they are for: a thousand files thrown away look for
    /// their trash once. Those of other disks are let go after each job.
    known: Arc<Mutex<HashMap<PathBuf, Arc<Bin>>>>,
}

/// Whether `folder` is called as the trash of one person at the top of a disk.
fn is_own_of_disk(folder: &Path) -> bool {
    let name = folder.file_name().unwrap_or_default();
    name.as_encoded_bytes().starts_with(b".Trash-")
}

impl Bins {
    /// The person's own.
    pub(crate) fn system() -> Self {
        Self {
            home: paths::data_home().join("Trash"),
            disks: Disks::Mounted,
            barren: Arc::default(),
            user: rustix::process::getuid().as_raw(),
            known: Arc::default(),
        }
    }

    /// A trash at `home` for everything but what is below one of `disks`, which are treated as
    /// disks of their own; those that are `barren` can have none. For tests, which must not touch the
    /// person's.
    pub(crate) fn at(home: &Path, disks: &[PathBuf], barren: &[PathBuf]) -> Self {
        Self {
            home: home.to_path_buf(),
            disks: Disks::These(disks.into()),
            barren: barren.into(),
            ..Self::system()
        }
    }

    /// Closes the trash folders of all disks but the one with the home folder: a disk on which
    /// one is open cannot be unmounted. A job that uses them meanwhile keeps them until its end.
    pub(crate) fn let_go(&self) {
        lock(&self.known).retain(|key, _| key.as_os_str().is_empty());
    }

    /// For putting many things in the trash one after the other.
    pub(crate) fn throwing(&self) -> Throwing<'_> {
        Throwing {
            bins: self,
            last: None,
        }
    }

    /// Puts what is at `at` in the trash; it was called `original` until a moment ago.
    pub(crate) fn put_as(&self, at: &Place, original: Option<&Path>) -> io::Result<Item> {
        at.look()?;
        let real = real_of(&at.path());
        let bin = self.bin_for(real.parent().unwrap_or(&real))?;
        put_in(&bin, at, &original.map_or(real, real_of))
    }

    /// The highest folder of the disk that `folder` is on, none for the one with the home trash.
    fn disk_of(&self, folder: &Path) -> Option<PathBuf> {
        match &self.disks {
            Disks::These(disks) => {
                let within = disks.iter().filter(|top| folder.starts_with(top));
                within.max_by_key(|top| top.as_os_str().len()).cloned()
            }
            Disks::Mounted => {
                // The home trash may not exist yet, nor the folder it goes in: the disk it will
                // be on is that of the nearest folder above it that does.
                let home = self.home.ancestors().find_map(mount_of);
                (mount_of(folder) != home).then(|| top_of(&folder.join("x")))
            }
        }
    }

    /// Whether there can be no trash for what is in `folder`, whose path has no links. None is made
    /// to find that out.
    pub(crate) fn is_missing(&self, folder: &Path) -> bool {
        self.disk_of(folder)
            .is_some_and(|top| self.barren.contains(&top) || Bin::is_missing(&top, self.user))
    }

    /// The trash for what is in `folder`, whose path has no links: its disk is looked for from
    /// there up.
    fn bin_for(&self, folder: &Path) -> io::Result<Arc<Bin>> {
        let top = self.disk_of(folder);
        let key = top.clone().unwrap_or_default();
        if let Some(bin) = lock(&self.known).get(&key)
            // It may have been emptied away, or its disk swapped for another.
            && bin.is_there()
        {
            return Ok(Arc::clone(bin));
        }
        let bin = match &top {
            Some(top) if self.barren.contains(top) => {
                return Err(no_place(&io::ErrorKind::PermissionDenied.into()));
            }
            Some(top) => Bin::on_disk(top, self.user)?,
            None => Bin::home(&self.home)?,
        };
        let bin = Arc::new(bin);
        let mut bins = lock(&self.known);
        if bins.len() >= MOST_BINS {
            // Each holds two folders open.
            bins.clear();
        }
        bins.insert(key, Arc::clone(&bin));
        Ok(bin)
    }

    /// Each trash is a folder of its own that is shown as it is.
    #[expect(clippy::unused_self, reason = "elsewhere it is asked for its place")]
    pub(crate) fn is_gathered(&self, _: &Path) -> bool {
        false
    }

    /// Every program looks for itself.
    #[expect(clippy::unused_self, reason = "elsewhere tests tell nobody")]
    pub(crate) fn tell(&self) {}

    /// The folder with the things in the person's own.
    pub(crate) fn front(&self) -> PathBuf {
        self.home.join("files")
    }

    /// Whether what `folder` has in it was thrown away.
    pub(crate) fn has_things_in(&self, folder: &Path) -> bool {
        folder.ends_with("files")
            && folder.parent().is_some_and(|bin| {
                let above = bin.parent().and_then(Path::file_name);
                bin == self.home || is_own_of_disk(bin) || above.is_some_and(|name| name == SHARED)
            })
    }

    /// Whether `folder` is the person's own trash or one of a disk.
    pub(crate) fn is_trash(&self, folder: &Path) -> bool {
        folder == self.home || folder.ends_with(SHARED) || is_own_of_disk(folder)
    }

    /// The trash folders there are, the one in the home folder first.
    pub(crate) fn folders(&self) -> Vec<PathBuf> {
        let mut found = vec![self.home.clone()];
        let tops = match &self.disks {
            Disks::Mounted => mounted(),
            Disks::These(tops) => tops.to_vec(),
        };
        for top in tops {
            for folder in [
                top.join(".Trash").join(self.user.to_string()),
                top.join(format!(".Trash-{}", self.user)),
            ] {
                if !found.contains(&folder) && self.bin_at(&folder).is_ok() {
                    found.push(folder);
                }
            }
        }
        found
    }

    /// What is in the trash that has its things in `folder`.
    pub(crate) fn list_around(&self, folder: &Path) -> Vec<Item> {
        folder
            .parent()
            .map_or_else(Vec::new, |bin| self.list_in(bin))
    }

    /// What is in the trash folder at `folder`, one of [`folders`](Self::folders).
    pub(crate) fn list_in(&self, folder: &Path) -> Vec<Item> {
        let Ok(bin) = self.bin_at(folder) else {
            return Vec::new();
        };
        let mut names = Names::default();
        // An error partway leaves what came before it.
        let _ = names.read(&bin.info);
        let one = |index| {
            let info_name = names.os(index);
            let name = info_name.as_bytes().strip_suffix(info::SUFFIX.as_bytes())?;
            // One without a name, or with the name of a folder above, stands for a whole folder.
            let name = valid(OsStr::from_bytes(name)).ok()?;
            let (path, deleted) = info::read(&read_info(&bin, info_name)?)?;
            Some(Item {
                file: folder.join("files").join(name),
                original: match &bin.top {
                    Some(top) => below(top, &path)?,
                    None => path,
                },
                deleted,
            })
        };
        (0..names.len()).filter_map(one).collect()
    }

    /// The trash at `path`, open, if it is there and may be trusted.
    fn bin_at(&self, path: &Path) -> io::Result<Bin> {
        if path == self.home {
            Bin::home_there(path)
        } else {
            Bin::disk_there(path, self.user)
        }
    }

    /// What is at `file` in a trash, and when it was thrown away. Its path is not followed again:
    /// a link may have come into it.
    pub(crate) fn find(&self, file: &Path) -> io::Result<(Kept, Option<i64>)> {
        let nowhere = || io::Error::from(io::ErrorKind::NotFound);
        let files = file.parent().filter(|files| files.ends_with("files"));
        let bin = self.bin_at(files.and_then(Path::parent).ok_or_else(nowhere)?)?;
        let name = valid(file.file_name().unwrap_or_default())?;
        let text = read_info(&bin, &info::of(name)).ok_or_else(nowhere)?;
        let (_, deleted) = info::read(&text).ok_or_else(nowhere)?;
        let kept = Kept {
            at: bin.files.beside(name),
            info: bin.info,
        };
        Ok((kept, deleted))
    }
}

/// What the info file called `name` says. A link is not followed, nor a pipe waited for.
fn read_info(bin: &Bin, name: &OsStr) -> Option<Vec<u8>> {
    let file = bin.info.file(name).ok()?;
    let mut text = Vec::new();
    let is_plain = file.metadata().ok()?.is_file();
    file.take(info::LARGEST).read_to_end(&mut text).ok()?;
    is_plain.then_some(text)
}

/// Something in a trash, as it lies there.
pub(crate) struct Kept {
    pub(crate) at: Place,
    info: Folder,
}

impl Kept {
    /// Takes away what the trash knows of it, once it is gone.
    pub(crate) fn forget(self) -> io::Result<()> {
        self.info.remove_file(&info::of(self.at.name()))
    }
}

/// Where something on the disk whose highest folder is `top` was, by the `path` that its trash
/// has for it. A disk may come from anywhere, and what it says must not lead off it: such a
/// thing goes back to the top.
fn below(top: &Path, path: &Path) -> Option<PathBuf> {
    // A whole path replaces the top it is joined to.
    let whole = top.join(path);
    let is_plain = |part| matches!(part, Component::RootDir | Component::Normal(_));
    if whole.starts_with(top) && whole.components().all(is_plain) {
        Some(whole)
    } else {
        path.file_name().map(|name| top.join(name))
    }
}

/// Puts things in the trash one after the other. What is in one folder goes to one trash, which is
/// looked for once.
pub(crate) struct Throwing<'a> {
    bins: &'a Bins,
    last: Option<Last>,
}

/// The folder something was thrown away from.
struct Last {
    at: Place,
    /// Where that is, links followed.
    folder: PathBuf,
    bin: Arc<Bin>,
}

impl Throwing<'_> {
    /// The same with several, [`AT_ONCE`] at most, and an answer for each.
    pub(crate) fn put_all(&mut self, paths: &[impl AsRef<Path>]) -> Vec<io::Result<Item>> {
        paths.iter().map(|path| self.put(path.as_ref())).collect()
    }

    /// As [`Trash::put`](crate::Trash::put).
    pub(crate) fn put(&mut self, path: &Path) -> io::Result<Item> {
        let path = std::path::absolute(path)?;
        if let Some(Last { at, folder, bin }) = &self.last
            && path.parent() == Some(at.folder_path())
        {
            let at = at.near(&path)?;
            at.look()?;
            match put_in(bin, &at, &folder.join(at.name())) {
                // Somebody did away with the trash meanwhile.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                done => return done,
            }
        }
        let at = Place::new(&path)?;
        at.look()?;
        let mut folder = real_of(&path);
        folder.pop();
        let bin = self.bins.bin_for(&folder)?;
        let item = put_in(&bin, &at, &folder.join(at.name()))?;
        self.last = Some(Last { at, folder, bin });
        Ok(item)
    }
}

/// Puts what is at `at` in `bin`, as what was at `original`.
fn put_in(bin: &Bin, at: &Place, original: &Path) -> io::Result<Item> {
    let written = match &bin.top {
        // Another disk may be mounted somewhere else next time.
        Some(top) => original.strip_prefix(top).unwrap_or(original),
        None => original,
    };
    let text = info::write(written, time::now());
    // As it is read again: it has the time of the clock on the wall, which comes twice in autumn.
    let deleted = info::read(text.as_bytes()).and_then(|(_, deleted)| deleted);
    let name = original.file_name().unwrap_or(at.name());
    for number in 1.. {
        let name = numbered(name, number);
        let info_name = info::of(&name);
        // The name is taken by making its info file, which only one program can do.
        let mut file = match bin.info.new_private_file(&info_name) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let to = bin.files.beside(name);
        let gone = file
                .write_all(text.as_bytes())
                // Something may lie there without its info; it is not replaced either.
                .and_then(|()| at.move_to(&to));
        match gone {
            Ok(()) => {
                return Ok(Item {
                    file: to.path(),
                    original: original.to_path_buf(),
                    deleted,
                });
            }
            Err(error) => {
                let _ = bin.info.remove_file(&info_name);
                match error.kind() {
                    io::ErrorKind::AlreadyExists => {}
                    // Never as itself: a move would take the first for its own, and the second
                    // means that there is no trash.
                    io::ErrorKind::CrossesDevices | io::ErrorKind::Unsupported => {
                        return Err(out_of_order(&error));
                    }
                    _ => return Err(error),
                }
            }
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Trash folders held open at a time.
const MOST_BINS: usize = 16;

/// "name", then "name.2", "name.3" and on, short enough for a folder to hold.
fn numbered(name: &OsStr, number: u32) -> OsString {
    let bytes = name.as_bytes();
    let mut out = bytes.get(..NAME_KEEPS).unwrap_or(bytes).to_vec();
    if number > 1 {
        let shown = if number <= NUMBERS {
            u64::from(number)
        } else {
            let clock = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
            clock.map_or(0, |since| since.as_micros() as u64) + u64::from(number)
        };
        out.extend_from_slice(format!(".{shown}").as_bytes());
    }
    OsString::from_vec(out)
}

/// The highest folder of everything mounted that can have files thrown away.
fn mounted() -> Vec<PathBuf> {
    // The kernel's own have no trash, and asking at an automounter's mounts things.
    const NEVER: [&str; 14] = [
        "proc",
        "sysfs",
        "cgroup",
        "cgroup2",
        "devpts",
        "devtmpfs",
        "autofs",
        "mqueue",
        "debugfs",
        "tracefs",
        "securityfs",
        "bpf",
        "pstore",
        "nsfs",
    ];
    let mounts = mounts::all().into_iter();
    let mounts = mounts.filter(|mount| !NEVER.contains(&mount.kind.as_str()));
    mounts.map(|mount| mount.path).collect()
}
