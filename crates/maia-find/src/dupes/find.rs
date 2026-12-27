use std::ffi::CStr;
use std::fs::File;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::SystemTime;

use maia_base::files::{open_plain, read_exact_at};
use maia_base::folder::{About, Kind};
use maia_base::work::Cancel;
use maia_base::{extents, names, time};
use maia_fs::mounts::{DriveKind, kind_of};
use maia_fs::walk::{Folder, Options, on_virtual, walk};

use super::hash::{Hash, Key};
use super::{Copy, Set};
use crate::builds::skip_in;
use crate::parallel;
use crate::read::open_at_rest;

/// The most files compared, some 100 bytes each.
const MOST: usize = 3_000_000;
/// What is read of a large file at its beginning and at its end before reading all of it.
const BLOCK: usize = 16 << 10;
/// Files up to this are read whole at once.
const SMALL: u64 = 4 * BLOCK as u64;
/// Bytes read at a time; between two reads it is asked whether to go on.
const CHUNK: usize = 256 << 10;
/// Files looked at together. Sets are told after each such batch, so the biggest come soon.
const BATCH: usize = 1024;
/// How often a file is looked at that was written a moment ago.
const TRIES: usize = 5;

/// News of a search for duplicates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum News {
    /// Files met so far.
    Counted(usize),
    /// Files of a shared size compared so far, of how many.
    Compared(usize, usize),
    Set(Set),
}

struct One {
    folder: u32,
    name: u32,
    size: u64,
    /// 0 when the disk does not tell files apart.
    number: u64,
    /// A file written since then is left out.
    modified: SystemTime,
}

/// The number of a file in half the room. Some disks use both halves, and the lower one alone is
/// the same for many files there.
pub(super) fn short(number: u128) -> u64 {
    const APART: u64 = 0x9e37_79b9_7f4a_7c15;
    let high = (number >> 64) as u64;
    (number as u64).wrapping_add(high.wrapping_mul(APART))
}

#[derive(Default)]
struct Part {
    folders: Vec<PathBuf>,
    names: Vec<u8>,
    files: Vec<One>,
}

impl Part {
    fn folder(&self, file: &One) -> &Path {
        self.folders
            .get(file.folder as usize)
            .map_or(Path::new(""), PathBuf::as_path)
    }

    fn name(&self, file: &One) -> &CStr {
        self.names
            .get(file.name as usize..)
            .and_then(|bytes| CStr::from_bytes_until_nul(bytes).ok())
            .unwrap_or_default()
    }

    fn path(&self, file: &One) -> PathBuf {
        self.folder(file)
            .join(names::os(self.name(file).to_bytes()))
    }
}

/// A file with the part that knows its name.
type Known<'a> = (&'a Part, &'a One);

/// Every set of duplicates below `root`, the biggest files first. Not looked at: hidden files and
/// folders, build output and installed packages, links, and other file systems. Empty files are
/// all alike and are left out; the names of one file are one file.
pub(crate) fn find(root: &Path, cancel: &Cancel, tell: &(impl Fn(News) + Sync)) {
    if on_virtual(root) {
        return;
    }
    let parts = list(root, cancel, tell);
    let mut files: Vec<Known<'_>> = parts
        .iter()
        .flat_map(|part| part.files.iter().map(move |file| (part, file)))
        .collect();
    let path_order = |a: &Known<'_>, b: &Known<'_>| {
        a.0.folder(a.1)
            .cmp(b.0.folder(b.1))
            .then_with(|| a.0.name(a.1).cmp(b.0.name(b.1)))
    };
    files.sort_unstable_by(|a, b| {
        (b.1.size, a.1.number)
            .cmp(&(a.1.size, b.1.number))
            .then_with(|| path_order(a, b))
    });
    files.dedup_by(|next, kept| next.1.number == kept.1.number && kept.1.number != 0);
    let files: Vec<Known<'_>> = files
        .chunk_by(|a, b| a.1.size == b.1.size)
        .filter(|same| same.len() > 1)
        .flatten()
        .copied()
        .collect();
    // A disk that turns loses more by jumping about than several threads win.
    let threads = if kind_of(root) == DriveKind::Hdd {
        1
    } else {
        4
    };
    let compare = Compare {
        key: Key::new(),
        cancel,
        threads,
    };
    let done = AtomicUsize::new(0);
    for batch in batches(&files) {
        let batch = files.get(batch).unwrap_or_default();
        let keys = compare.keys(batch, Compare::ends, || {
            tell(News::Compared(done.fetch_add(1, Relaxed) + 1, files.len()));
        });
        let (mut small, mut large) = (Vec::new(), Vec::new());
        for group in alike(keys) {
            let whole = group.first().is_some_and(|file| file.1.size <= SMALL);
            if whole { &mut small } else { &mut large }.push(group);
        }
        let large: Vec<Known<'_>> = large.into_iter().flatten().collect();
        small.extend(alike(compare.keys(&large, Compare::whole, || {})));
        if cancel.is_cancelled() {
            return;
        }
        let mut sets: Vec<Set> = small.into_iter().map(set).collect();
        sets.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.first().cmp(&b.first())));
        for set in sets {
            tell(News::Set(set));
        }
    }
}

fn list(root: &Path, cancel: &Cancel, tell: &(impl Fn(News) + Sync)) -> Vec<Part> {
    let options = Options {
        hidden: false,
        other_disks: false,
        threads: 0,
    };
    let total = AtomicUsize::new(0);
    let visit = |folder: &mut Folder<'_>, (): &(), part: &mut Part| {
        skip_in(folder);
        let before = part.files.len();
        for at in 0..folder.names.len() {
            if folder.names.is_private(at) || folder.names.what(at) != Kind::File {
                continue;
            }
            let Ok(about) = folder.names.look(folder.open, at) else {
                continue;
            };
            let Ok(name) = u32::try_from(part.names.len()) else {
                break;
            };
            // To compare one that is kept elsewhere would bring all of it here.
            if about.size == 0 || about.is_away {
                continue;
            }
            part.names.extend_from_slice(folder.names.name(at));
            part.names.push(0);
            part.files.push(One {
                folder: part.folders.len() as u32,
                name,
                size: about.size,
                number: short(about.id.number),
                modified: about.modified,
            });
        }
        let new = part.files.len() - before;
        if new > 0 {
            part.folders.push(folder.path.to_path_buf());
            let all = total.fetch_add(new, Relaxed) + new;
            tell(News::Counted(all));
            if all > MOST {
                folder.skip_all();
            }
        }
    };
    // A root that can't be read has no files.
    walk(root, &options, cancel, (), visit).unwrap_or_default()
}

/// Cuts the files, sorted by size, into batches that don't part files of one size.
fn batches(files: &[Known<'_>]) -> Vec<Range<usize>> {
    let (mut out, mut from, mut at) = (Vec::new(), 0, 0);
    for same in files.chunk_by(|a, b| a.1.size == b.1.size) {
        at += same.len();
        if at - from >= BATCH {
            out.push(from..at);
            from = at;
        }
    }
    out.push(from..at);
    out
}

/// The files in groups of one size and one key, in the order they came.
fn alike(mut keyed: Vec<(Known<'_>, u128)>) -> Vec<Vec<Known<'_>>> {
    keyed.sort_by(|a, b| (b.0.1.size, a.1).cmp(&(a.0.1.size, b.1)));
    keyed
        .chunk_by(|a, b| a.0.1.size == b.0.1.size && a.1 == b.1)
        .filter(|same| same.len() > 1)
        .map(|same| same.iter().map(|one| one.0).collect())
        .collect()
}

struct Compare<'a> {
    key: Key,
    cancel: &'a Cancel,
    threads: usize,
}

impl Compare<'_> {
    /// Reads every file by `how`; one that can't be read, or changed, has no key.
    fn keys<'f>(
        &self,
        files: &[Known<'f>],
        how: impl Fn(&Self, &File, u64, &mut [u8]) -> io::Result<Hash> + Sync,
        done: impl Fn() + Sync,
    ) -> Vec<(Known<'f>, u128)> {
        let one = |buffer: &mut Vec<u8>, at: usize| {
            let known = files.get(at)?;
            buffer.resize(CHUNK, 0);
            let key = self.key_of(known, &how, buffer);
            done();
            Some((*known, key?))
        };
        let keys = parallel::map(files.len(), self.threads, self.cancel, one);
        keys.into_iter().flatten().flatten().collect()
    }

    fn key_of(
        &self,
        (part, one): &Known<'_>,
        how: impl Fn(&Self, &File, u64, &mut [u8]) -> io::Result<Hash>,
        buffer: &mut [u8],
    ) -> Option<u128> {
        let file = open_plain(&part.path(one))?;
        let as_met = || {
            About::of(&file).is_ok_and(|about| {
                short(about.id.number) == one.number
                    && about.size == one.size
                    && about.modified == one.modified
            })
        };
        if !as_met() {
            return None;
        }
        let hash = how(self, &file, one.size, buffer).ok()?;
        as_met().then(|| hash.finish())
    }

    /// The whole of a small file; the beginning and the end of a large one.
    fn ends(&self, file: &File, size: u64, buffer: &mut [u8]) -> io::Result<Hash> {
        if size <= SMALL {
            return self.whole(file, size, buffer);
        }
        let mut hash = Hash::new(self.key);
        for from in [0, size - BLOCK as u64] {
            let block = buffer.get_mut(..BLOCK).unwrap_or_default();
            read_exact_at(file, block, from)?;
            hash.add(block);
        }
        Ok(hash)
    }

    fn whole(&self, file: &File, size: u64, buffer: &mut [u8]) -> io::Result<Hash> {
        let mut hash = Hash::new(self.key);
        let mut at = 0;
        while at < size {
            if self.cancel.is_cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let length = usize::try_from(size - at).map_or(CHUNK, |left| left.min(CHUNK));
            let chunk = buffer.get_mut(..length).unwrap_or_default();
            read_exact_at(file, chunk, at)?;
            hash.add(chunk);
            at += length as u64;
        }
        Ok(hash)
    }
}

/// A set, the copy to keep first: the oldest, which is most likely the original. Of several as old
/// it is the one with the shorter path.
fn set(mut group: Vec<Known<'_>>) -> Set {
    group.sort_by_cached_key(|(part, one)| {
        let path = part.path(one);
        (one.modified, path.as_os_str().len(), path)
    });
    let size = group.first().map_or(0, |file| file.1.size);
    let mut seen: Vec<Vec<(u64, u64, u64)>> = Vec::new();
    let files = group.iter().map(|(part, one)| {
        let path = part.path(one);
        let file = open_plain(&path);
        let has_others = file.as_ref().and_then(|file| About::of(file).ok());
        let has_others = has_others.is_some_and(|about| about.links > 1);
        let places = file.and_then(|file| extents::of(&file));
        let shares = places.as_ref().is_some_and(|places| seen.contains(places));
        seen.extend(places);
        Copy {
            modified: time::seconds(one.modified),
            takes_none: shares || has_others,
            path,
        }
    });
    Set {
        size,
        files: files.collect(),
    }
}

/// Whether the two files hold the same bytes, read to the end. They must be plain files, apart
/// from each other, and stay as they are meanwhile.
pub(crate) fn same_bytes(a: &Path, b: &Path, cancel: &Cancel) -> io::Result<bool> {
    let open = |path: &Path| {
        let file = open_at_rest(path)?;
        let about = settled(&file, cancel)?;
        if about.kind == Kind::File {
            Ok((file, about))
        } else {
            Err(io::Error::from(io::ErrorKind::InvalidInput))
        }
    };
    let ((a, about_a), (b, about_b)) = (open(a)?, open(b)?);
    if about_a.size != about_b.size || about_a.id == about_b.id {
        return Ok(false);
    }
    let (mut left, mut right) = (vec![0; CHUNK], vec![0; CHUNK]);
    let mut at = 0;
    while at < about_a.size {
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let length = usize::try_from(about_a.size - at).map_or(CHUNK, |rest| rest.min(CHUNK));
        let (left, right) = (left.get_mut(..length), right.get_mut(..length));
        let (left, right) = (left.unwrap_or_default(), right.unwrap_or_default());
        read_exact_at(&a, left, at)?;
        read_exact_at(&b, right, at)?;
        if left != right {
            return Ok(false);
        }
        at += length as u64;
    }
    Ok(stayed(&a, &about_a) && stayed(&b, &about_b))
}

/// What the file is, once a change from now on is sure to show. One that is written to all the
/// time is an error.
pub(super) fn settled(file: &File, cancel: &Cancel) -> io::Result<About> {
    for _ in 0..TRIES {
        let about = About::of(file)?;
        let rest = about.unsure_for();
        if rest.is_zero() {
            return Ok(about);
        }
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        std::thread::sleep(rest);
    }
    Err(io::Error::other("it is being written to"))
}

/// Whether nobody wrote to the file since it was `before`, which has to be [`settled`].
pub(super) fn stayed(file: &File, before: &About) -> bool {
    About::of(file).is_ok_and(|now| {
        (now.size, now.modified, now.changed) == (before.size, before.modified, before.changed)
    })
}
