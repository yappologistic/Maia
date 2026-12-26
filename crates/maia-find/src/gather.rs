//! The files below a folder, listed on several threads and put in path order.
//!
//! A search that stops after so many results has to look at the files in an order that does not
//! change, or it finds something else every time. Listing first costs little: names take a small
//! part of the time their files do.

use std::cmp::Ordering;
use std::ffi::{CStr, OsStr};
use std::io;
use std::ops::Range;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

use maia_base::work::{Cancel, threads};
use maia_fs::walk::{Folder, Options, open_folder, walk};
use rustix::fs::{CWD, FileType};

/// The most files listed. Their names take about 100 MB then; a project or a home that has more
/// is searched as far as this.
const MOST: usize = 3_000_000;

/// Files read by one thread before it takes the next ones.
const HANDFUL: usize = 16;

/// Names in the order a listing shows them: letters in either case together, then by their bytes.
pub(crate) fn name_order(a: &[u8], b: &[u8]) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        let first = a
            .iter()
            .zip(b)
            .map(|(a, b)| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()))
            .find(|order| order.is_ne());
        return first.unwrap_or_else(|| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    }
    let lower = |name| String::from_utf8_lossy(name).to_lowercase();
    lower(a).cmp(&lower(b)).then_with(|| a.cmp(b))
}

#[derive(Clone, Copy, Debug)]
struct File {
    folder: u32,
    /// Where its name starts in the arena; it ends in a nul.
    name: u32,
}

/// Files below a folder, in path order.
#[derive(Debug, Default)]
pub(crate) struct Files {
    folders: Vec<PathBuf>,
    names: Vec<u8>,
    list: Vec<File>,
}

impl Files {
    pub(crate) fn len(&self) -> usize {
        self.list.len()
    }

    pub(crate) fn folder(&self, index: usize) -> &Path {
        self.list
            .get(index)
            .and_then(|file| self.folders.get(file.folder as usize))
            .map_or(Path::new(""), PathBuf::as_path)
    }

    pub(crate) fn name(&self, index: usize) -> &CStr {
        self.list
            .get(index)
            .and_then(|file| self.names.get(file.name as usize..))
            .and_then(|bytes| CStr::from_bytes_until_nul(bytes).ok())
            .unwrap_or_default()
    }

    pub(crate) fn path(&self, index: usize) -> PathBuf {
        self.folder(index)
            .join(OsStr::from_bytes(self.name(index).to_bytes()))
    }

    /// Hands every file to `each` on several threads, a handful of neighbours at a time and those
    /// handfuls in order. `each` gets the number of the handful, the files in it, and a thing to
    /// open them with; it says whether to go on.
    pub(crate) fn read<L: Default>(
        &self,
        cancel: &Cancel,
        each: impl Fn(&mut L, usize, Range<usize>, &mut Opener<'_>) -> bool + Sync,
    ) {
        let next = AtomicUsize::new(0);
        let work = || {
            let mut own = L::default();
            let mut opener = Opener {
                files: self,
                folder: None,
            };
            loop {
                let handful = next.fetch_add(1, Relaxed);
                let from = handful * HANDFUL;
                if from >= self.len() || cancel.is_cancelled() {
                    return;
                }
                let range = from..(from + HANDFUL).min(self.len());
                if !each(&mut own, handful, range, &mut opener) {
                    // Everyone else finds nothing left to take.
                    next.store(usize::MAX / HANDFUL / 2, Relaxed);
                }
            }
        };
        let count = threads(8).min(self.len().div_ceil(HANDFUL)).max(1);
        std::thread::scope(|scope| {
            for _ in 1..count {
                scope.spawn(work);
            }
            work();
        });
    }
}

/// Opens files by their number, keeping their folder open from one to the next.
pub(crate) struct Opener<'a> {
    files: &'a Files,
    folder: Option<(u32, OwnedFd)>,
}

impl Opener<'_> {
    /// The folder of a file, open, and the file's name in it.
    pub(crate) fn place(&mut self, index: usize) -> io::Result<(BorrowedFd<'_>, &CStr)> {
        let files = self.files;
        let folder = files.list.get(index).map_or(0, |file| file.folder);
        let open = match self.folder.take() {
            Some((number, open)) if number == folder => open,
            _ => open_folder(CWD, files.folder(index), true)?,
        };
        let (_, open) = self.folder.insert((folder, open));
        Ok((OwnedFd::as_fd(open), files.name(index)))
    }

    pub(crate) fn open(&mut self, index: usize) -> io::Result<std::fs::File> {
        let (folder, name) = self.place(index)?;
        crate::read::open_at(folder, name)
    }
}

/// What one thread of the walk found.
#[derive(Default)]
struct Part {
    names: Vec<u8>,
    entries: Vec<Entry>,
    folders: Vec<Found>,
}

#[derive(Clone, Copy)]
struct Entry {
    /// Where the name starts in the arena of the part.
    name: u32,
    length: u16,
    folder: bool,
}

struct Found {
    number: u32,
    above: u32,
    path: PathBuf,
    entries: Range<usize>,
}

impl Found {
    fn name(&self) -> &[u8] {
        self.path.file_name().unwrap_or_default().as_bytes()
    }
}

/// Lists the files below `root`. `choose` sees every folder, with what was passed down to it, puts
/// the numbers of the files it wants in the list, and skips the folders it does not.
pub(crate) fn gather<S: Clone + Send>(
    root: &Path,
    options: &Options,
    cancel: &Cancel,
    first: S,
    choose: impl Fn(&mut Folder<'_>, &S, &mut Vec<usize>) -> S + Sync,
) -> io::Result<Files> {
    let count = AtomicU32::new(0);
    let total = AtomicUsize::new(0);
    let parts = walk(
        root,
        options,
        cancel,
        (first, 0),
        |folder, (state, above), part: &mut Part| {
            let number = count.fetch_add(1, Relaxed);
            let mut wanted = Vec::new();
            let below = choose(folder, state, &mut wanted);
            if total.fetch_add(wanted.len(), Relaxed) + wanted.len() > MOST {
                folder.skip_all();
                return (below, number);
            }
            part.add(folder, wanted, number, *above);
            (below, number)
        },
    )?;
    Ok(join(&parts, count.into_inner() as usize))
}

impl Part {
    fn add(&mut self, folder: &Folder<'_>, mut wanted: Vec<usize>, number: u32, above: u32) {
        let names = folder.names;
        let files = wanted.len();
        wanted.extend((0..names.len()).filter(|&at| names.what(at) == FileType::Directory));
        if files == 0 && wanted.is_empty() {
            return;
        }
        wanted.sort_unstable_by(|&a, &b| name_order(names.name(a), names.name(b)));
        let from = self.entries.len();
        for at in wanted {
            let name = names.name_c(at).to_bytes_with_nul();
            let Ok(start) = u32::try_from(self.names.len()) else {
                break;
            };
            self.names.extend_from_slice(name);
            self.entries.push(Entry {
                name: start,
                length: name.len() as u16,
                folder: names.what(at) == FileType::Directory,
            });
        }
        self.folders.push(Found {
            number,
            above,
            path: folder.path.to_path_buf(),
            entries: from..self.entries.len(),
        });
    }
}

/// Goes through the folders from the root down and writes the files out in order.
fn join(parts: &[Part], count: usize) -> Files {
    // Where each folder was put, and the folders inside each.
    let mut places: Vec<Option<(&Part, &Found)>> = vec![None; count];
    let mut inside: Vec<Vec<u32>> = vec![Vec::new(); count];
    for part in parts {
        for found in &part.folders {
            if let Some(place) = places.get_mut(found.number as usize) {
                *place = Some((part, found));
            }
            if found.number != 0
                && let Some(inside) = inside.get_mut(found.above as usize)
            {
                inside.push(found.number);
            }
        }
    }
    let place = |number: u32| places.get(number as usize).copied().flatten();
    let name = |number: u32| place(number).map_or(&[][..], |(_, found)| found.name());
    for inside in &mut inside {
        inside.sort_unstable_by(|&a, &b| name_order(name(a), name(b)));
    }
    let mut out = Files::default();
    out.list
        .reserve_exact(parts.iter().map(|part| part.entries.len()).sum());
    // The folder, its number in the result, the entries left in it, and the folders left in it.
    let mut open = Vec::new();
    let enter = |number: u32, out: &mut Files| {
        let (part, found) = place(number)?;
        out.folders.push(found.path.clone());
        let entries = part.entries.get(found.entries.clone())?;
        Some((part, out.folders.len() - 1, entries.iter(), number, 0))
    };
    open.extend(enter(0, &mut out));
    while let Some((part, folder, entries, number, child)) = open.last_mut() {
        let Some(entry) = entries.next() else {
            open.pop();
            continue;
        };
        let start = entry.name as usize;
        let bytes = part.names.get(start..start + usize::from(entry.length));
        let bytes = bytes.unwrap_or_default();
        if entry.folder {
            let next = inside
                .get(*number as usize)
                .and_then(|inside| inside.get(*child));
            // One that was skipped or could not be read has nothing to show.
            if let Some(&next) = next
                && bytes.strip_suffix(b"\0") == Some(name(next))
            {
                *child += 1;
                open.extend(enter(next, &mut out));
            }
        } else if let Ok(at) = u32::try_from(out.names.len()) {
            out.names.extend_from_slice(bytes);
            out.list.push(File {
                folder: *folder as u32,
                name: at,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Tree;
    use std::sync::Mutex;

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "it is how a walk passes things down"
    )]
    fn all(folder: &mut Folder<'_>, (): &(), wanted: &mut Vec<usize>) {
        wanted.extend(
            (0..folder.names.len()).filter(|&at| folder.names.what(at) == FileType::RegularFile),
        );
        for at in 0..folder.names.len() {
            if folder.names.name(at) == b"skipped" {
                folder.skip(at);
            }
        }
    }

    fn listed(tree: &Tree) -> Vec<String> {
        let files = gather(tree.root(), &Options::default(), &Cancel::new(), (), all).unwrap();
        (0..files.len())
            .map(|at| crate::project::relative(&files.path(at), tree.root()))
            .collect()
    }

    #[test]
    fn files_come_in_path_order_with_folders_among_them() {
        let tree = Tree::new("gather");
        for path in [
            "b/2",
            "b/10",
            "b/c/x",
            "a.txt",
            "B.txt",
            "skipped/x",
            "c",
            "Ärger",
            "ä/1",
            "empty/e/x",
        ] {
            tree.file(path, "");
        }
        tree.folder("nothing");
        let wanted = [
            "a.txt",
            "b/10",
            "b/2",
            "b/c/x",
            "B.txt",
            "c",
            "empty/e/x",
            "ä/1",
            "Ärger",
        ];
        for _ in 0..20 {
            assert_eq!(listed(&tree), wanted);
        }
    }

    #[test]
    fn every_file_is_read_once_and_a_stop_is_heard() {
        let tree = Tree::new("gather-read");
        for n in 0..500 {
            tree.file(&format!("d{}/f{n}", n % 7), n.to_string());
        }
        let files = gather(tree.root(), &Options::default(), &Cancel::new(), (), all).unwrap();
        let seen = Mutex::new(Vec::new());
        files.read(&Cancel::new(), |(): &mut (), _, range, opener| {
            for at in range {
                let text = io::read_to_string(opener.open(at).unwrap()).unwrap();
                assert_eq!(format!("f{text}").as_bytes(), files.name(at).to_bytes());
                seen.lock().unwrap().push(at);
            }
            true
        });
        let mut seen = seen.into_inner().unwrap();
        seen.sort_unstable();
        assert_eq!(seen, (0..500).collect::<Vec<_>>());
        let handfuls = AtomicUsize::new(0);
        files.read(&Cancel::new(), |(): &mut (), _, _, _| {
            handfuls.fetch_add(1, Relaxed);
            false
        });
        assert!(handfuls.into_inner() <= 8, "one for each thread at most");
    }
}
