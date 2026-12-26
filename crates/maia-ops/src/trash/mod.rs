//! The trash, as the freedesktop.org specification has it, shared with every other program:
//! things put in, listed, put back and deleted for good.
//!
//! A file goes to the trash of its own disk (see [`Trash`]), so that throwing away a film is a
//! rename and not a copy.

mod bin;
mod info;
#[cfg(test)]
pub(crate) mod tests;

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use maia_base::files::read_start;
use maia_base::work::lock;
use maia_base::{paths, time};
use maia_fs::walk::Names;
use rustix::fs::{AtFlags, CWD, Mode, OFlags, StatxFlags, openat, statx, unlinkat};
use rustix::io::Errno;

use crate::place::{Place, valid};
use crate::remove;
use bin::{Bin, mount_of, out_of_order, top_of};

/// How much of a name is kept in the trash: with a number and ".trashinfo" it has to fit in the
/// 255 bytes a name has. The whole name is in the `.trashinfo` file.
const NAME_KEEPS: usize = 220;
/// Numbers tried one after the other for a name that is taken. After that they are drawn from
/// the clock: the ten thousandth "New file" must not try ten thousand names.
const NUMBERS: u32 = 16;

/// Something in the trash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Where it is now, in the trash's `files` folder.
    pub file: PathBuf,
    /// The file that says where it was.
    pub info: PathBuf,
    /// Where it was.
    pub original: PathBuf,
    /// When it was thrown away, in seconds since 1970. Not every program writes a date that can
    /// be read.
    pub deleted: Option<i64>,
}

#[derive(Clone, Debug)]
enum Disks {
    /// What is mounted, asked each time.
    Mounted,
    /// The highest folders of these alone.
    These(Arc<[PathBuf]>),
}

/// Every trash of one person. Clones are the same.
///
/// The one in the home folder takes what is on that disk. Any other disk has its own at its top:
/// `.Trash/<user number>` where an administrator set that up, else `.Trash-<user number>`.
#[derive(Clone, Debug)]
pub struct Trash {
    home: PathBuf,
    disks: Disks,
    user: u32,
    /// The bins used so far, by the mount they are for: a thousand files thrown away look for
    /// their trash once. Those of other disks are let go after each job.
    bins: Arc<Mutex<HashMap<PathBuf, Arc<Bin>>>>,
}

impl Trash {
    /// The person's own.
    pub fn system() -> Self {
        Self {
            home: paths::data_home().join("Trash"),
            disks: Disks::Mounted,
            user: rustix::process::getuid().as_raw(),
            bins: Arc::default(),
        }
    }

    /// A trash at `home` for everything but what is below one of `disks`, which are treated as
    /// disks of their own. For tests, which must not touch the person's.
    pub fn at(home: &Path, disks: &[PathBuf]) -> Self {
        Self {
            home: home.to_path_buf(),
            disks: Disks::These(disks.into()),
            ..Self::system()
        }
    }

    /// Puts `path` in the trash. A link goes itself, not what it points to; those on the way to
    /// it are followed, and the item says where it really was.
    ///
    /// The error is of kind `Unsupported` when there can be no trash on its disk, and only then.
    pub fn put(&self, path: &Path) -> io::Result<Item> {
        let item = self.throwing().put(path);
        self.let_go();
        item
    }

    /// Puts the file at `at` in the trash as what was at `original` until a moment ago: that is
    /// where it is put back to. For a file that a newer one took the place of.
    pub fn put_named(&self, at: &Path, original: &Path) -> io::Result<Item> {
        let item = self.put_as(&Place::new(at)?, Some(original));
        self.let_go();
        item
    }

    /// Closes the trash folders of all disks but the one with the home folder: a disk on which
    /// one is open cannot be unmounted. A job that uses them meanwhile keeps them until its end.
    pub(crate) fn let_go(&self) {
        lock(&self.bins).retain(|key, _| key.as_os_str().is_empty());
    }

    /// For putting many things in the trash one after the other.
    pub(crate) fn throwing(&self) -> Throwing<'_> {
        Throwing {
            trash: self,
            last: None,
        }
    }

    /// Puts what is at `at` in the trash; it was called `original` until a moment ago.
    pub(crate) fn put_as(&self, at: &Place, original: Option<&Path>) -> io::Result<Item> {
        at.stat()?;
        let real = real(&at.path());
        let bin = self.bin_for(real.parent().unwrap_or(&real))?;
        put_in(&bin, at, &original.map_or(real, self::real))
    }

    /// The trash for what is in `folder`, whose path has no links: its disk is looked for from
    /// there up.
    fn bin_for(&self, folder: &Path) -> io::Result<Arc<Bin>> {
        let (key, top) = match &self.disks {
            Disks::These(disks) => {
                let within = disks.iter().filter(|top| folder.starts_with(top));
                let top = within.max_by_key(|top| top.as_os_str().len()).cloned();
                (top.clone().unwrap_or_default(), top)
            }
            Disks::Mounted => {
                // The home trash may not exist yet, nor the folder it goes in: the disk it will
                // be on is that of the nearest folder above it that does.
                let home = self.home.ancestors().find_map(mount_of);
                if mount_of(folder) == home {
                    (PathBuf::new(), None)
                } else {
                    let top = top_of(&folder.join("x"));
                    (top.clone(), Some(top))
                }
            }
        };
        if let Some(bin) = lock(&self.bins).get(&key)
            // It may have been emptied away, or its disk swapped for another.
            && bin.is_there()
        {
            return Ok(Arc::clone(bin));
        }
        let bin = match &top {
            Some(top) => Bin::on_disk(top, self.user)?,
            None => Bin::home(&self.home)?,
        };
        let bin = Arc::new(bin);
        let mut bins = lock(&self.bins);
        if bins.len() >= MOST_BINS {
            // Each holds two folders open.
            bins.clear();
        }
        bins.insert(key, Arc::clone(&bin));
        Ok(bin)
    }

    /// The trash folders there are, the one in the home folder first.
    pub fn folders(&self) -> Vec<PathBuf> {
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

    /// Everything in every trash. It reads a small file for each: for a worker.
    pub fn list(&self) -> Vec<Item> {
        let folders = self.folders();
        folders
            .iter()
            .flat_map(|folder| self.list_in(folder))
            .collect()
    }

    /// What is in the trash folder at `folder`, one of [`folders`](Self::folders).
    pub fn list_in(&self, folder: &Path) -> Vec<Item> {
        let Ok(bin) = self.bin_at(folder) else {
            return Vec::new();
        };
        let mut names = Names::default();
        // An error partway leaves what came before it.
        let _ = names.read(&bin.info);
        let one = |index| {
            let info_name = OsStr::from_bytes(names.name(index));
            let name = info_name.as_bytes().strip_suffix(info::SUFFIX.as_bytes())?;
            // One without a name, or with the name of a folder above, stands for a whole folder.
            let name = valid(OsStr::from_bytes(name)).ok()?;
            let (path, deleted) = info::read(&read_info(&bin, info_name)?)?;
            Some(Item {
                file: folder.join("files").join(name),
                info: folder.join("info").join(info_name),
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

    /// The trash that `item` is in, and its place there. Its path is not followed again: a link
    /// may have come into it.
    fn find(&self, item: &Item) -> io::Result<(Bin, Place)> {
        let files = item.file.parent().filter(|files| files.ends_with("files"));
        let bin = files
            .and_then(Path::parent)
            .ok_or(io::ErrorKind::NotFound)?;
        let bin = self.bin_at(bin)?;
        let at = bin
            .files
            .beside(valid(item.file.file_name().unwrap_or_default())?);
        Ok((bin, at))
    }

    /// Where `item` is in the trash.
    pub(crate) fn place_of(&self, item: &Item) -> io::Result<Place> {
        self.find(item).map(|(_, at)| at)
    }

    /// Takes away what the trash knows of `item`, which has left it.
    pub(crate) fn forget(&self, item: &Item) -> io::Result<()> {
        self.find(item).and_then(|(bin, _)| forget(&bin, item))
    }

    /// Whether `path` is the folder a trash keeps its files in.
    pub fn is_files_folder(&self, path: &Path) -> bool {
        let Some(bin) = path.parent().filter(|_| path.ends_with("files")) else {
            return false;
        };
        let named = |path: Option<&Path>, begin: &[u8]| {
            path.and_then(Path::file_name)
                .is_some_and(|name| name.as_bytes().starts_with(begin))
        };
        let ours = bin == self.home
            || named(Some(bin), b".Trash-")
            || bin.parent().is_some_and(|above| above.ends_with(".Trash"));
        ours && bin.join("info").is_dir()
    }

    /// Puts `item` back where it was. Refused when something else is there by now.
    pub fn restore(&self, item: &Item) -> io::Result<()> {
        self.restore_as(item, &item.original)
    }

    /// Puts `item` back at `to`: its own place, or another name. Its folder is made again when it
    /// is gone. Refused when something is there.
    pub fn restore_as(&self, item: &Item, to: &Path) -> io::Result<()> {
        let (bin, at) = self.find(item)?;
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder)?;
        }
        at.move_to(&Place::new(to)?)?;
        // It is back; a leftover info file only points at nothing.
        let _ = forget(&bin, item);
        Ok(())
    }

    /// Deletes `item` for good.
    pub fn purge(&self, item: &Item) -> io::Result<()> {
        let (bin, at) = self.find(item)?;
        if at.taken() {
            remove::ours(&at)?;
        }
        forget(&bin, item)
    }

    /// Deletes for good what was thrown away before `cutoff`, and says how many things that were.
    /// What has no date that can be read stays.
    pub fn empty_older(&self, cutoff: i64) -> usize {
        let old = |item: &Item| item.deleted.is_some_and(|deleted| deleted < cutoff);
        let items = self.list().into_iter().filter(old);
        items.filter(|item| self.purge(item).is_ok()).count()
    }

    /// The trash by where things were, for looking up many.
    pub(crate) fn index(&self) -> Index {
        let mut index = Index::default();
        for item in self.list() {
            index.add(item);
        }
        index
    }
}

/// What the info file called `name` says. A link is not followed, nor a pipe waited for.
fn read_info(bin: &Bin, name: &OsStr) -> Option<Vec<u8>> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = std::fs::File::from(openat(&bin.info, name, flags, Mode::empty()).ok()?);
    let mut text = Vec::new();
    let is_plain = file.metadata().ok()?.is_file();
    file.take(info::LARGEST).read_to_end(&mut text).ok()?;
    is_plain.then_some(text)
}

/// Takes the info file of `item` out of `bin`.
fn forget(bin: &Bin, item: &Item) -> io::Result<()> {
    let name = valid(item.info.file_name().unwrap_or_default())?;
    Ok(unlinkat(&bin.info, name, AtFlags::empty())?)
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

/// `path` with the links on the way to it followed, and not one that it is itself. A link to a
/// folder on another disk would hide which disk that is, and one thing would be known by two
/// paths. Folders that are gone stay as they are called.
fn real(path: &Path) -> PathBuf {
    let Some((folder, name)) = path.parent().zip(path.file_name()) else {
        return path.to_owned();
    };
    let above = folder.ancestors().find_map(|above| {
        let there = above.canonicalize().ok()?;
        Some(there.join(folder.strip_prefix(above).ok()?))
    });
    above.unwrap_or_else(|| folder.to_owned()).join(name)
}

/// Puts things in the trash one after the other. What is in one folder goes to one trash, which is
/// looked for once.
pub(crate) struct Throwing<'a> {
    trash: &'a Trash,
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
    /// As [`Trash::put`].
    pub(crate) fn put(&mut self, path: &Path) -> io::Result<Item> {
        let path = std::path::absolute(path)?;
        if let Some(Last { at, folder, bin }) = &self.last
            && path.parent() == Some(at.folder_path())
        {
            let at = at.near(&path)?;
            at.stat()?;
            match put_in(bin, &at, &folder.join(at.name())) {
                // Somebody did away with the trash meanwhile.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                done => return done,
            }
        }
        let at = Place::new(&path)?;
        at.stat()?;
        let mut folder = real(&path);
        folder.pop();
        let bin = self.trash.bin_for(&folder)?;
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
    let now = time::now();
    let text = info::write(written, now);
    let name = original.file_name().unwrap_or(at.name());
    for number in 1.. {
        let name = numbered(name, number);
        let mut info_name = name.clone();
        info_name.push(info::SUFFIX);
        // The name is taken by making its info file, which only one program can do.
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW;
        let made = openat(
            &bin.info,
            &info_name,
            flags | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        );
        let mut file = match made {
            Ok(file) => std::fs::File::from(file),
            Err(Errno::EXIST) => continue,
            Err(error) => return Err(error.into()),
        };
        let to = bin.files.beside(name);
        let gone = file
                .write_all(text.as_bytes())
                // Something may lie there without its info; it is not replaced either.
                .and_then(|()| at.move_to(&to));
        let info = bin.path.join("info").join(&info_name);
        match gone {
            Ok(()) => {
                return Ok(Item {
                    file: to.path(),
                    info,
                    original: original.to_path_buf(),
                    deleted: Some(now),
                });
            }
            Err(error) => {
                let _ = unlinkat(&bin.info, &info_name, AtFlags::empty());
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

/// What the trash has, by where it was, links followed.
#[derive(Debug, Default)]
pub(crate) struct Index(HashMap<PathBuf, Vec<Item>>);

impl Index {
    pub(crate) fn add(&mut self, item: Item) {
        let versions = self.0.entry(real(&item.original)).or_default();
        versions.push(item);
    }

    /// The version of `path` thrown away last, and by `by` when that is given: one that went
    /// later belongs to a later change. It is taken out of the index, as it is about to go.
    pub(crate) fn take_newest(&mut self, path: &Path, by: Option<SystemTime>) -> Option<Item> {
        let versions = self.0.get_mut(&real(path))?;
        // Dates count seconds. Two versions thrown away in one second are told apart by when
        // each was moved, which its file's change time says.
        let when = |item: &Item| moved(&item.file);
        let in_time =
            |item: &Item, by: SystemTime| match item.deleted.map(|at| at.cmp(&time::seconds(by))) {
                Some(Ordering::Less) => true,
                Some(Ordering::Greater) => false,
                Some(Ordering::Equal) | None => when(item).is_none_or(|moved| moved <= by),
            };
        let (at, _) = versions
            .iter()
            .enumerate()
            .filter(|(_, item)| by.is_none_or(|by| in_time(item, by)))
            .max_by(|(_, a), (_, b)| {
                (a.deleted, when(a), &a.file).cmp(&(b.deleted, when(b), &b.file))
            })?;
        Some(versions.swap_remove(at))
    }

    pub(crate) fn has(&self, path: &Path) -> bool {
        self.0
            .get(&real(path))
            .is_some_and(|versions| !versions.is_empty())
    }
}

/// When the file at `path` was last moved or changed.
fn moved(path: &Path) -> Option<SystemTime> {
    let about = statx(CWD, path, AtFlags::SYMLINK_NOFOLLOW, StatxFlags::CTIME).ok()?;
    let since = std::time::Duration::new(
        u64::try_from(about.stx_ctime.tv_sec).ok()?,
        about.stx_ctime.tv_nsec,
    );
    Some(SystemTime::UNIX_EPOCH + since)
}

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
    const LARGEST: u64 = 4 << 20;
    // The kernel's own have no trash, and asking at an automounter's mounts things.
    const NEVER: [&[u8]; 14] = [
        b"proc",
        b"sysfs",
        b"cgroup",
        b"cgroup2",
        b"devpts",
        b"devtmpfs",
        b"autofs",
        b"mqueue",
        b"debugfs",
        b"tracefs",
        b"securityfs",
        b"bpf",
        b"pstore",
        b"nsfs",
    ];
    // `read_start` takes plain files, which this is; it says no length, and needs none.
    let table = read_start(Path::new("/proc/self/mountinfo"), LARGEST).unwrap_or_default();
    let line = |line: &[u8]| {
        let mut fields = line.split(|&byte| byte == b' ');
        let top = crate::job::disks::unescape(fields.nth(4)?);
        let kind = fields.skip_while(|field| *field != b"-").nth(1)?;
        (!NEVER.contains(&kind)).then_some(top)
    };
    table
        .split(|&byte| byte == b'\n')
        .filter_map(line)
        .collect()
}
