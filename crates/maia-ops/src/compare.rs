//! Two folders side by side: what only one of them has, what is newer or of another size, and
//! what it takes to make one like the other, all the way down and shown before anything is done.

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use maia_base::time;
use maia_base::work::{Cancel, lock, threads};
use maia_fs::walk::{Names, open_folder};
use rustix::fs::{AtFlags, CWD, FileType, Stat, statat};

use crate::crew::share;
use crate::job::Task;
use crate::measure::size_of;

/// How much later a date must be to count as newer. FAT, on most sticks and cards, rounds to an
/// even second, so a copy kept there can read up to two seconds behind the file it came from, and
/// with less than this it would be copied again at every sync.
const SLACK: Duration = Duration::from_secs(2);

/// Whether one date is later than another by more than disks round them. Any date is newer than
/// none.
pub fn newer(one: Option<SystemTime>, other: Option<SystemTime>) -> bool {
    let Some(one) = one else { return false };
    other
        .and_then(|other| other.checked_add(SLACK))
        .is_none_or(|other| one > other)
}

/// What is said about an entry when its folder is compared with another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// The other folder has nothing of its name and kind.
    Only,
    /// It is newer than the one of its name there.
    Newer,
    /// The one of its name there has another size.
    Size,
    /// A folder on both sides, with something different inside (see [`differs`]).
    Inside,
}

/// An entry of a listing, as far as comparing needs it.
#[derive(Clone, Copy, Debug)]
pub struct Entry<'a> {
    /// Its name.
    pub name: &'a [u8],
    /// Whether it is a folder, or a link to one.
    pub folder: bool,
    /// Its length; not looked at for folders.
    pub size: u64,
    /// When it was last changed.
    pub modified: Option<SystemTime>,
}

/// The marks of the entries of one folder against those of the other, in the order of `ours`.
/// Folders that both have get none here, as that takes a look inside.
pub fn marks(ours: &[Entry<'_>], theirs: &[Entry<'_>]) -> Vec<Option<Mark>> {
    let by_name: HashMap<&[u8], &Entry<'_>> =
        theirs.iter().map(|entry| (entry.name, entry)).collect();
    let mark = |entry: &Entry<'_>| match by_name.get(entry.name) {
        Some(other) if other.folder == entry.folder => {
            if entry.folder {
                None
            } else if newer(entry.modified, other.modified) {
                Some(Mark::Newer)
            } else {
                (entry.size != other.size).then_some(Mark::Size)
            }
        }
        _ => Some(Mark::Only),
    };
    ours.iter().map(mark).collect()
}

/// Whether one of the two folders holds the other, links followed. A sync of a folder into one
/// inside it would copy without end, and the other way round what is synced would itself be among
/// what "only there" is. One folder on both sides does not count: there is nothing to do.
pub fn one_inside_other(a: &Path, b: &Path) -> bool {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let (a, b) = (real(a), real(b));
    a != b && (a.starts_with(&b) || b.starts_with(&a))
}

/// What a sync would do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// New there: from here, to there.
    pub copy: Vec<(PathBuf, PathBuf)>,
    /// Newer here, or of another kind; the one there goes to the trash.
    pub update: Vec<(PathBuf, PathBuf)>,
    /// Only there. A mirror puts these in the trash.
    pub extra: Vec<PathBuf>,
    /// There under the same name with something else in them, and not older: which of the two is
    /// the right one is not for a sync to say, so they stay.
    pub differs: Vec<PathBuf>,
    /// The size of what is copied.
    pub bytes: u64,
    /// Folders that could not be read, on either side. Nothing below them is planned: taken for
    /// empty, one here would put its whole twin under what is only there.
    pub unreadable: Vec<PathBuf>,
}

impl Plan {
    /// The task that does it. With `mirror`, what is only there goes to the trash.
    pub fn task(&self, mirror: bool) -> Option<Task> {
        let copies: Vec<_> = self.copy.iter().chain(&self.update).cloned().collect();
        let remove = if mirror {
            self.extra.clone()
        } else {
            Vec::new()
        };
        (!copies.is_empty() || !remove.is_empty()).then_some(Task::Sync { copies, remove })
    }
}

/// Plans to bring what is in the folder `from` into the folder `to`. Nothing is planned when one
/// is inside the other. `None` when it was cancelled: half a plan is not one.
pub fn plan(from: &Path, to: &Path, cancel: &Cancel) -> Option<Plan> {
    if one_inside_other(from, to) {
        return Some(Plan::default());
    }
    let found = Mutex::new(Plan::default());
    let first = vec![Pair {
        above: None,
        name: PathBuf::new(),
        from: from.to_path_buf(),
        to: to.to_path_buf(),
    }];
    share(threads(8), first, |pair, more| {
        if cancel.is_cancelled() {
            return;
        }
        let Some((here, there)) = pair.open(|side| lock(&found).unreadable.push(side)) else {
            return;
        };
        let mut plan = Plan::default();
        let mut below = Vec::new();
        for (name, about) in &here.entries {
            let name = Path::new(name);
            let both = || (pair.from.join(name), pair.to.join(name));
            match there.entries.get(name.as_os_str()) {
                None => plan.copy.push(both()),
                Some(other) if is_folder(about) && is_folder(other) => {
                    let (from, to) = both();
                    let above = (Arc::clone(&here.folder), Arc::clone(&there.folder));
                    below.push(Pair {
                        above: Some(above),
                        name: name.to_path_buf(),
                        from,
                        to,
                    });
                }
                Some(other)
                    if is_folder(about) != is_folder(other)
                        || newer(modified(about), modified(other)) =>
                {
                    plan.update.push(both());
                }
                Some(other) if kind(about) != kind(other) || about.st_size != other.st_size => {
                    plan.differs.push(both().1);
                }
                Some(_) => {}
            }
        }
        let extra = there.entries.keys();
        let extra = extra.filter(|name| !here.entries.contains_key(*name));
        plan.extra.extend(extra.map(|name| pair.to.join(name)));
        let mut found = lock(&found);
        found.copy.append(&mut plan.copy);
        found.update.append(&mut plan.update);
        found.extra.append(&mut plan.extra);
        found.differs.append(&mut plan.differs);
        drop(found);
        more.add(below);
    });
    let mut plan = found.into_inner().unwrap_or_default();
    plan.copy.sort_unstable();
    plan.update.sort_unstable();
    plan.extra.sort_unstable();
    plan.differs.sort_unstable();
    plan.unreadable.sort_unstable();
    let sources = plan.copy.iter().chain(&plan.update);
    let sources: Vec<PathBuf> = sources.map(|(from, _)| from.clone()).collect();
    plan.bytes = size_of(&sources, cancel).bytes;
    (!cancel.is_cancelled()).then_some(plan)
}

/// Whether two folders have anything different in them, all the way down: something only one of
/// them has, or of another kind, size or date. What cannot be read may well be different, so it
/// counts. `None` when it was cancelled.
pub fn differs(a: &Path, b: &Path, cancel: &Cancel) -> Option<bool> {
    let different = AtomicBool::new(false);
    let first = vec![Pair {
        above: None,
        name: PathBuf::new(),
        from: a.to_path_buf(),
        to: b.to_path_buf(),
    }];
    share(threads(4), first, |pair, more| {
        if cancel.is_cancelled() || different.load(Ordering::Relaxed) {
            return;
        }
        let Some((here, there)) = pair.open(|_| different.store(true, Ordering::Relaxed)) else {
            return;
        };
        let mut below = Vec::new();
        let mut same = here.entries.len() == there.entries.len();
        for (name, about) in &here.entries {
            let Some(other) = there.entries.get(name).filter(|_| same) else {
                same = false;
                break;
            };
            if kind(about) != kind(other) {
                same = false;
            } else if is_folder(about) {
                let above = (Arc::clone(&here.folder), Arc::clone(&there.folder));
                below.push(Pair {
                    above: Some(above),
                    name: name.into(),
                    from: pair.from.join(name),
                    to: pair.to.join(name),
                });
            } else {
                let (one, two) = (modified(about), modified(other));
                same = about.st_size == other.st_size && !newer(one, two) && !newer(two, one);
            }
        }
        if same {
            more.add(below);
        } else {
            different.store(true, Ordering::Relaxed);
        }
    });
    (!cancel.is_cancelled()).then(|| different.into_inner())
}

/// Two folders of one name still to be compared.
struct Pair {
    /// The folders they are in, open; none for the first pair, which goes by its paths.
    above: Option<(Arc<OwnedFd>, Arc<OwnedFd>)>,
    name: PathBuf,
    from: PathBuf,
    to: PathBuf,
}

struct Side {
    folder: Arc<OwnedFd>,
    entries: HashMap<std::ffi::OsString, Stat>,
}

impl Pair {
    /// Reads both sides. `unreadable` gets each that cannot be.
    fn open(&self, unreadable: impl Fn(PathBuf)) -> Option<(Side, Side)> {
        let read = |above: Option<&Arc<OwnedFd>>, path: &Path| {
            let folder = match above {
                Some(above) => open_folder(above, &self.name, false),
                // The person chose these two, by a link or not.
                None => open_folder(CWD, path, true),
            };
            let side = folder.and_then(Side::read);
            side.map_err(|_| unreadable(path.to_path_buf())).ok()
        };
        let here = read(self.above.as_ref().map(|above| &above.0), &self.from);
        let there = read(self.above.as_ref().map(|above| &above.1), &self.to);
        here.zip(there)
    }
}

impl Side {
    /// A folder's entries with what they are themselves, links not followed. An error when any
    /// part cannot be read: a listing with holes would plan wrong.
    fn read(folder: OwnedFd) -> io::Result<Self> {
        let mut names = Names::default();
        names.read(&folder)?;
        let mut entries = HashMap::with_capacity(names.len());
        for index in 0..names.len() {
            let name = names.name_c(index);
            let flags = AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT;
            let about = statat(&folder, name, flags)?;
            entries.insert(OsStr::from_bytes(name.to_bytes()).to_owned(), about);
        }
        Ok(Self {
            folder: Arc::new(folder),
            entries,
        })
    }
}

fn kind(about: &Stat) -> FileType {
    FileType::from_raw_mode(about.st_mode)
}

pub(crate) fn is_folder(about: &Stat) -> bool {
    kind(about) == FileType::Directory
}

pub(crate) fn modified(about: &Stat) -> Option<SystemTime> {
    time::from_seconds(about.st_mtime).checked_add(Duration::from_nanos(about.st_mtime_nsec))
}

/// Paths marked [`Mark::Inside`]: which of the folders both sides have differ inside. It looks
/// through one after the other and tells `found` of each at once, as big ones take a while.
pub fn look_inside(pairs: &[(PathBuf, PathBuf)], cancel: &Cancel, mut found: impl FnMut(usize)) {
    for (index, (a, b)) in pairs.iter().enumerate() {
        match differs(a, b, cancel) {
            None => return,
            Some(true) => found(index),
            Some(false) => {}
        }
    }
}
