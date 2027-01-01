//! Archives in lists: a path below an archive's own is a folder in it.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use maia_base::work::Cancel;
use maia_fs::listing::{About, Batch, Builder};
use maia_fs::stats::{Known, Total};
use maia_ops::archive::{Archives, Listing, Lock, is_archive};

use crate::tab::{InArchive, ReadArchive, Trouble};

/// Reads folders in archives with `archives`, and has `known` told what is in the folders there.
pub fn reader(archives: Archives, known: Known) -> ReadArchive {
    Arc::new(move |path| read(&archives, path, |totals| known.told(totals)))
}

/// What is in the folder `path` of an archive; `None` when no file on the way there is one. An archive
/// that a job is writing anew is waited for.
fn read(
    archives: &Archives,
    path: &Path,
    tell: impl Fn(Vec<(PathBuf, Total)>),
) -> Option<InArchive> {
    archives.look(path, || match read_now(archives, path, &tell) {
        sure @ Some(Ok(_) | Err(Trouble::Locked(..))) => Ok(sure),
        unsure => Err(unsure),
    })
}

fn read_now(
    archives: &Archives,
    path: &Path,
    tell: impl Fn(Vec<(PathBuf, Total)>),
) -> Option<InArchive> {
    let archive = archive_at(path)?;
    let below = path.strip_prefix(archive).ok()?;
    let listing = match archives.list(archive, &Cancel::new()) {
        Ok(listing) => listing,
        Err(error) => {
            return Some(Err(match Lock::of(&error) {
                Some(lock) => Trouble::Locked(archive.into(), lock),
                None => Trouble::Said(maia_base::say::error(&error)),
            }));
        }
    };
    if !listing.is_folder(below) {
        return Some(Err(Trouble::Gone));
    }
    let totals = totals(&listing, below).into_iter();
    let totals = totals.map(|(folder, total)| (path.join(folder), total));
    tell(totals.collect());
    Some(Ok((archive.into(), batch(&listing, below))))
}

/// The archive that is on the way to `path`, or is it. The disk is asked only about what is called
/// like one.
fn archive_at(path: &Path) -> Option<&Path> {
    let mut on_the_way = path.ancestors();
    on_the_way.find(|above| is_archive(above) && above.is_file())
}

/// Whether `path` is in an archive, so that no program finds it.
pub fn is_packed(path: &Path) -> bool {
    path.parent().and_then(archive_at).is_some()
}

/// What is in each folder that is directly in `below`, by its name.
fn totals<'a>(listing: &'a Listing, below: &Path) -> HashMap<&'a OsStr, Total> {
    let mut totals: HashMap<&OsStr, Total> = HashMap::new();
    for item in listing.all() {
        let mut names = item.path.strip_prefix(below).into_iter().flatten();
        let Some(folder) = names.next() else { continue };
        if names.next().is_some() {
            let total = totals.entry(folder).or_default();
            total.size += item.size.unwrap_or_default();
            *if item.folder {
                &mut total.folders
            } else {
                &mut total.files
            } += 1;
        } else if item.folder {
            totals.entry(folder).or_default();
        }
    }
    totals
}

fn batch(listing: &Listing, below: &Path) -> Batch {
    let mut builder = Builder::top();
    for item in listing.folder(below) {
        let Some(name) = item.path.file_name() else {
            continue;
        };
        let modified = item
            .modified
            .map(|time| match time.duration_since(UNIX_EPOCH) {
                Ok(since) => i64::try_from(since.as_nanos()).unwrap_or(i64::MAX),
                Err(before) => {
                    i64::try_from(before.duration().as_nanos()).map_or(i64::MIN, |nanos| -nanos)
                }
            });
        let about = About::made_up(item.folder, item.size.unwrap_or_default(), modified);
        builder.item(name.as_encoded_bytes(), &about);
    }
    builder.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    use maia_base::Wake;
    use maia_base::tool::Tools;
    use maia_fs::listing::Listing as Items;
    use maia_ops::archive::{Change, can_change};
    use maia_ops::undo::Stack;
    use maia_ops::{Engine, Task, Trash};

    /// A tar with `notes/a.txt` and `top.txt`, written by hand.
    fn tar() -> Vec<u8> {
        let mut bytes = Vec::new();
        for name in ["notes/a.txt", "top.txt"] {
            let mut head = [0_u8; 512];
            head[..name.len()].copy_from_slice(name.as_bytes());
            head[100..107].copy_from_slice(b"0000644");
            head[124..135].copy_from_slice(b"00000000003");
            head[136..147].copy_from_slice(b"14000000000");
            head[148..156].fill(b' ');
            head[156] = b'0';
            let sum: u32 = head.iter().map(|byte| u32::from(*byte)).sum();
            head[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
            bytes.extend(head);
            let mut body = [0_u8; 512];
            body[..3].copy_from_slice(b"abc");
            bytes.extend(body);
        }
        bytes.extend([0; 1024]);
        bytes
    }

    fn names(root: &Path, batch: Batch) -> Vec<PathBuf> {
        let mut items = Items::new(root);
        items.push(batch);
        (0..items.end()).filter_map(|id| items.path(id)).collect()
    }

    #[test]
    fn a_path_below_an_archive_is_a_folder_in_it() {
        let dir = maia_testkit::TempFolder::new();
        let archive = dir.path().join("old.tar");
        std::fs::write(&archive, tar()).unwrap();
        let archives = Archives::new(Tools::system());

        let (at, batch) = read(&archives, &archive, |_| {}).unwrap().unwrap();
        assert_eq!(at, archive);
        assert_eq!(
            names(&archive, batch),
            [archive.join("notes"), archive.join("top.txt")]
        );
        let below = archive.join("notes");
        let (_, batch) = read(&archives, &below, |_| {}).unwrap().unwrap();
        assert_eq!(names(&below, batch), [below.join("a.txt")]);
    }

    #[test]
    fn what_is_not_in_an_archive_is_gone() {
        let dir = maia_testkit::TempFolder::new();
        let archive = dir.path().join("old.tar");
        std::fs::write(&archive, tar()).unwrap();
        let archives = Archives::new(Tools::system());
        for below in ["none", "top.txt"] {
            let found = read(&archives, &archive.join(below), |_| {}).unwrap();
            assert_eq!(found.err(), Some(Trouble::Gone), "{below}");
        }
        assert!(read(&archives, &dir.path().join("none"), |_| {}).is_none());
    }

    /// Ends the other thread, also when this one ends early: it would look for ever.
    struct Ends<'a>(&'a AtomicBool);

    impl Drop for Ends<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    /// A tab looks into an archive at any time, also while it is written anew or that is taken back.
    #[test]
    fn an_archive_is_there_all_the_time_while_it_is_changed() {
        let dir = maia_testkit::TempFolder::new();
        let archive = dir.path().join("old.tar");
        std::fs::write(&archive, tar()).unwrap();
        let tools = Tools::system();
        if can_change(&archive, &tools).is_err() {
            return;
        }
        let trash = Trash::at(&dir.path().join("trash"), &[]);
        let engine = Engine::new(trash, tools, Wake::none());
        let does = |task: Task| {
            let outcome = engine.start(task, false).wait();
            assert!(outcome.problems.is_empty(), "{:?}", outcome.problems);
            outcome.record.unwrap()
        };
        let mut stack = Stack::default();
        let is_over = AtomicBool::new(false);
        let (archives, archive) = (engine.archives(), &archive);
        std::thread::scope(|scope| {
            let ends = Ends(&is_over);
            let looks = scope.spawn(|| {
                let mut looks = 0;
                while !is_over.load(Ordering::Relaxed) {
                    let found = read(archives, archive, |_| {});
                    let found = found.map(|it| it.map(|(_, batch)| names(archive, batch).len()));
                    if found != Some(Ok(2)) {
                        return Err(found);
                    }
                    looks += 1;
                }
                Ok(looks)
            });
            for round in 0..20 {
                let (from, to) = (round % 2, (round + 1) % 2);
                let name = |n: i32| ["top.txt", "next.txt"][n as usize];
                let change = Change::Rename(vec![(name(from).into(), name(to).into())]);
                let archive = archive.clone();
                stack.record(does(Task::ChangeArchive { archive, change }));
                if round % 2 == 0 {
                    let undo = stack.undo().unwrap();
                    stack.record(does(Task::Undo(undo)));
                    let redo = stack.redo().unwrap();
                    stack.record(does(Task::Undo(redo)));
                }
            }
            drop(ends);
            let looks = looks.join().unwrap().expect("it is there and can be read");
            assert!(looks > 0);
        });
    }
}
