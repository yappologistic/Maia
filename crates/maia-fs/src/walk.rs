//! Every folder below one, visited on several threads.
//!
//! The visitor gets a whole folder at a time: its names, what each is, and the folder itself,
//! open, so that a file in it is opened or asked about without walking its path again. It decides
//! what is entered and may pass something down to the folders below, such as the ignore rules
//! that hold there.

use std::collections::HashSet;
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};

use maia_base::work::{Cancel, lock, threads};
use rustix::fs::{AtFlags, CWD, FileType, StatxFlags, fstatfs, statx};

pub use crate::read::{Names, open_folder};

/// The deepest folder entered. Real trees stay far below; one that was made to be endless ends.
const DEEPEST: u16 = 512;

/// How far a walk goes.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Enter folders whose name begins with a dot.
    pub hidden: bool,
    /// Go on into other file systems mounted below. The kernel's own (such as `/proc`) and ones on
    /// a network are never entered from outside; they are walked only when the walk begins there.
    pub other_disks: bool,
    /// Threads to use at most; 0 leaves the choice to the walk.
    pub threads: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            hidden: true,
            other_disks: true,
            threads: 0,
        }
    }
}

/// A folder being visited.
#[derive(Debug)]
pub struct Folder<'a> {
    /// Its path, starting with the walk's root as it was given.
    pub path: &'a Path,
    /// Folders between the root and this one: 0 for the root itself.
    pub depth: u16,
    /// What is in it.
    pub names: &'a Names,
    /// The folder, open for `openat` and `statx`.
    pub open: BorrowedFd<'a>,
    /// The number of its file system.
    pub device: u64,
    root: &'a Path,
    skipped: &'a mut HashSet<usize>,
    skip_all: &'a mut bool,
}

impl Folder<'_> {
    /// Its path below the root; empty for the root.
    pub fn below_root(&self) -> &Path {
        self.path.strip_prefix(self.root).unwrap_or(self.path)
    }

    /// Leaves out the folder at `index` of [`names`](Self::names).
    pub fn skip(&mut self, index: usize) {
        self.skipped.insert(index);
    }

    /// Enters nothing below this folder.
    pub fn skip_all(&mut self) {
        *self.skip_all = true;
    }
}

struct Job<S> {
    path: PathBuf,
    depth: u16,
    device: u64,
    state: S,
}

struct Shared<S> {
    /// Folders any thread may take.
    jobs: Mutex<Vec<Job<S>>>,
    more: Condvar,
    /// Folders found and not yet done with. At 0 the walk is over.
    open: AtomicUsize,
    /// Threads waiting for a folder.
    idle: AtomicUsize,
    /// Folders entered, by file system and number: a bind mount can lead back to one.
    seen: Mutex<HashSet<(u64, u64)>>,
}

/// Visits `root` and every folder below it, and gives back what each thread gathered.
///
/// `visit` gets the folder, what was passed down to it (`first` for the root) and the thread's own
/// gathering. What it returns is passed to the folders inside. The order is by chance, except that a
/// folder comes before those in it. Folders that can't be read are left out; the error is the
/// root's, if that can't be.
pub fn walk<S, L>(
    root: &Path,
    options: &Options,
    cancel: &Cancel,
    first: S,
    visit: impl Fn(&mut Folder<'_>, &S, &mut L) -> S + Sync,
) -> io::Result<Vec<L>>
where
    S: Clone + Send,
    L: Default + Send,
{
    let (device, number) = identity(&open_folder(CWD, root, true)?)?;
    let shared = Shared {
        jobs: Mutex::new(vec![Job {
            path: root.to_path_buf(),
            depth: 0,
            device,
            state: first,
        }]),
        more: Condvar::new(),
        open: AtomicUsize::new(1),
        idle: AtomicUsize::new(0),
        seen: Mutex::new(HashSet::from([(device, number)])),
    };
    let count = if options.threads == 0 {
        threads(8)
    } else {
        options.threads
    };
    let mut gathered = Vec::with_capacity(count);
    std::thread::scope(|scope| {
        let work = || {
            let mut mine = L::default();
            serve(root, options, cancel, &shared, &visit, &mut mine);
            mine
        };
        let others: Vec<_> = (1..count).map(|_| scope.spawn(work)).collect();
        gathered.push(work());
        // A visitor that panicked loses its thread's part, no more.
        gathered.extend(others.into_iter().filter_map(|other| other.join().ok()));
    });
    Ok(gathered)
}

/// Counts a folder as done even when its visitor panics, so that the others end.
struct Done<'a, S>(&'a Shared<S>);

impl<S> Drop for Done<'_, S> {
    fn drop(&mut self) {
        if self.0.open.fetch_sub(1, Ordering::AcqRel) == 1 {
            let _held = lock(&self.0.jobs);
            self.0.more.notify_all();
        }
    }
}

fn serve<S: Clone, L>(
    root: &Path,
    options: &Options,
    cancel: &Cancel,
    shared: &Shared<S>,
    visit: &impl Fn(&mut Folder<'_>, &S, &mut L) -> S,
    gathered: &mut L,
) {
    let mut names = Names::default();
    let mut skipped = HashSet::new();
    // Folders found here and not shared yet; the deepest is taken first, which keeps it short.
    let mut own: Vec<Job<S>> = Vec::new();
    while let Some(job) = own.pop().or_else(|| wait(shared, cancel)) {
        let _done = Done(shared);
        if cancel.is_cancelled() {
            // Everything left is counted as done, here and by the others.
            for _ in own.drain(..) {
                drop(Done(shared));
            }
            continue;
        }
        let Some((open, device)) = enter(&job, options, shared) else {
            continue;
        };
        // What was read before an error is worth visiting.
        let _ = names.read(&open);
        skipped.clear();
        let mut skip_all = job.depth >= DEEPEST;
        let below = visit(
            &mut Folder {
                path: &job.path,
                depth: job.depth,
                names: &names,
                open: open.as_fd(),
                device,
                root,
                skipped: &mut skipped,
                skip_all: &mut skip_all,
            },
            &job.state,
            gathered,
        );
        if skip_all {
            continue;
        }
        let before = own.len();
        for index in 0..names.len() {
            let folder = names.what(index) == FileType::Directory;
            if folder && (options.hidden || !names.hidden(index)) && !skipped.contains(&index) {
                own.push(Job {
                    path: job
                        .path
                        .join(std::ffi::OsStr::from_bytes(names.name(index))),
                    depth: job.depth + 1,
                    device,
                    state: below.clone(),
                });
            }
        }
        shared.open.fetch_add(own.len() - before, Ordering::AcqRel);
        if own.len() > 1 && shared.idle.load(Ordering::Relaxed) > 0 {
            // The oldest half: those nearest the root, which lead to the most work.
            let half = own.len() / 2;
            lock(&shared.jobs).extend(own.drain(..half));
            shared.more.notify_all();
        }
    }
}

/// Takes a shared folder, or waits until there is one; `None` when the walk is over.
fn wait<S>(shared: &Shared<S>, cancel: &Cancel) -> Option<Job<S>> {
    let mut jobs = lock(&shared.jobs);
    loop {
        if let Some(job) = jobs.pop() {
            return Some(job);
        }
        if shared.open.load(Ordering::Acquire) == 0 || cancel.is_cancelled() {
            return None;
        }
        shared.idle.fetch_add(1, Ordering::Relaxed);
        // Woken by new work and by the end; the time limit only bounds how late a cancel is seen.
        let nap = std::time::Duration::from_millis(5);
        jobs = shared
            .more
            .wait_timeout(jobs, nap)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
        shared.idle.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Opens a folder, unless it was visited before or is on a disk not to be entered.
fn enter<S>(job: &Job<S>, options: &Options, shared: &Shared<S>) -> Option<(OwnedFd, u64)> {
    let open = open_folder(CWD, &job.path, job.depth == 0).ok()?;
    if job.depth == 0 {
        return Some((open, job.device));
    }
    let (device, number) = identity(&open).ok()?;
    if device != job.device {
        let kind = fstatfs(&open).map(|about| about.f_type).unwrap_or(0);
        if !options.other_disks || is_virtual(kind) || is_network(kind) {
            return None;
        }
    }
    lock(&shared.seen)
        .insert((device, number))
        .then_some((open, device))
}

/// The file system and number of an open folder.
fn identity(open: &OwnedFd) -> io::Result<(u64, u64)> {
    let about = statx(open, c"", AtFlags::EMPTY_PATH, StatxFlags::INO)?;
    Ok((
        rustix::fs::makedev(about.stx_dev_major, about.stx_dev_minor),
        about.stx_ino,
    ))
}

/// The kernel's own file systems: enormous, endless, or changed by being read.
fn is_virtual(kind: rustix::fs::FsWord) -> bool {
    matches!(
        kind,
        0x9fa0            // proc
        | 0x6265_6572     // sysfs
        | 0x1cd1          // devpts
        | 0x0027_e0eb     // cgroup
        | 0x6367_7270     // cgroup2
        | 0x6462_6720     // debugfs
        | 0x7472_6163     // tracefs
        | 0x7363_6673     // securityfs
        | 0xcafe_4a11     // bpf
        | 0x6165_676c     // pstore
        | 0x6265_6570     // configfs
        | 0x6573_5543     // fusectl
        | 0xde5e_81e4     // efivarfs
        | 0x1980_0202     // mqueue
        | 0x0187          // autofs: entering it mounts things
        | 0x4249_4e4d     // binfmt_misc
        | 0x6e73_6673 // nsfs
    )
}

/// File systems across a network: slow, and stuck when the other end is gone.
fn is_network(kind: rustix::fs::FsWord) -> bool {
    matches!(
        kind,
        0x6969            // NFS
        | 0x517b          // SMB
        | 0xff53_4d42     // CIFS
        | 0xfe53_4d42     // SMB 2
        | 0x5346_414f     // AFS
        | 0x00c3_6400     // Ceph
        | 0x564c          // NCP
        | 0x0102_1997 // 9P
    )
}

/// Whether `path` is on one of the kernel's own file systems, where nothing is worth counting.
pub fn on_virtual(path: &Path) -> bool {
    rustix::fs::statfs(path).is_ok_and(|about| is_virtual(about.f_type))
}

/// Whether `path` is on a network. This asks the file system, which can take long when it is.
pub fn on_network(path: &Path) -> bool {
    rustix::fs::statfs(path).is_ok_and(|about| is_network(about.f_type))
}

#[cfg(test)]
mod tests;
