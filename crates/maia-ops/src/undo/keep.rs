//! Undo and Redo for the next run: both lists in a file, written by a thread whenever they
//! change, and read by one at start. A change none of whose files are there any more is then
//! left out.
//!
//! Every window has lists of its own and writes the same file. Each puts its changes among those
//! of the others, and takes out what it took back; what others took back leaves its lists.

use std::collections::{HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use maia_base::files::{LARGEST_OWN, Loaded, Stamp, load_json, turn, write_whole};
use maia_base::work::{lock, start};
use maia_base::{Wake, paths, time};
use serde::{Deserialize, Serialize};

use super::stack::{Entry, MOST, Stack};
use super::{Change, Kind, Made};
use crate::trash::{Index, Trash};

/// How old a change may be at start. What was done a month ago is not what Undo is pressed for.
const OLDEST: i64 = 30 * 86_400;
/// The paths the changes kept may name together. Moving a whole tree shown flat names hundreds of
/// thousands, and the file would take seconds to read back.
const MOST_PATHS: usize = 100_000;
/// How long the file may be. A longer one is not read to its end, and all of it would be lost.
const MOST_BYTES: usize = LARGEST_OWN as usize - (1 << 20);
/// How many changes are known as taken back. Windows look at the file whenever it is written, so
/// none is ever far behind.
const MOST_GONE: usize = 1_000;

/// The file: both lists, oldest first.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Saved {
    // Each by itself, so that one that cannot be understood does not cost the others.
    undo: Vec<serde_json::Value>,
    redo: Vec<serde_json::Value>,
    /// Those that some window took out of the lists, the newest last.
    gone: Vec<u64>,
}

/// One change in it, and when it was made in seconds since 1970.
#[derive(Serialize, Deserialize)]
struct Line {
    /// Older versions had none.
    #[serde(default)]
    id: Option<u64>,
    at: i64,
    label: String,
    kind: Kind,
    /// Left out where it says nothing, and not known to every version.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    made: Made,
    /// Likewise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    left: Made,
}

type Lists = (VecDeque<Entry>, VecDeque<Entry>);

/// Keeps a [`Stack`] in its file.
#[derive(Debug, Default)]
pub struct Keeper {
    path: Option<PathBuf>,
    loading: Option<Receiver<Lists>>,
    /// The generation last given to be written.
    saved: u64,
    writer: Arc<Writer>,
    wake: Option<Wake>,
}

/// The write under way, if any, and the lists to be written after it.
#[derive(Debug, Default)]
struct Writer {
    slot: Mutex<Slot>,
    done: Condvar,
}

#[derive(Debug, Default)]
struct Slot {
    writing: bool,
    next: Option<Lists>,
    /// What left the lists here and is not written yet.
    gone: Vec<u64>,
    /// Somebody wrote where the file is.
    stirred: bool,
    /// The file as it was last seen.
    seen: Stamp,
    /// What others took out, for the lists here.
    news: HashSet<u64>,
}

impl Keeper {
    /// Where the lists are kept.
    pub fn default_path() -> PathBuf {
        paths::state_dir().join("undo.json")
    }

    /// Starts to read the lists at `path`; [`pump`](Self::pump) then takes them in.
    pub fn new(path: PathBuf, trash: &Trash, wake: &Wake) -> Self {
        let (send, loading) = channel();
        let (from, trash, bell) = (path.clone(), trash.clone(), wake.clone());
        start("undo", move || {
            // Nobody is there to take it when Maia was closed at once.
            let _ = send.send(read(&from, &trash));
            bell.wake();
        });
        Self {
            path: Some(path),
            loading: Some(loading),
            saved: 0,
            writer: Arc::default(),
            wake: Some(wake.clone()),
        }
    }

    /// Whether the lists of the last run are still to come.
    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    /// Something was written in the folder of the file, perhaps by another window: looks what
    /// that took back.
    pub fn look(&self) {
        lock(&self.writer.slot).stirred = true;
        self.work();
    }

    /// Takes in what was read, and has the lists written when they changed. Cheap: for every
    /// time something was recorded or the wake came. True when another window took back what was
    /// on the lists here.
    pub fn pump(&mut self, stack: &mut Stack) -> bool {
        if let Some(loading) = &self.loading {
            match loading.try_recv() {
                Ok((undo, redo)) => {
                    let changed = stack.generation != self.saved;
                    stack.restore(undo, redo);
                    if !changed {
                        self.saved = stack.generation;
                    }
                }
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => {}
            }
            self.loading = None;
        }
        let news = std::mem::take(&mut lock(&self.writer.slot).news);
        let is_less = !news.is_empty() && stack.forget(&news);
        if stack.generation != self.saved && self.path.is_some() {
            self.saved = stack.generation;
            let mut slot = lock(&self.writer.slot);
            // Written after the one under way; only the latest matters.
            slot.next = Some((stack.undo.clone(), stack.redo.clone()));
            slot.gone.append(&mut stack.gone);
            drop(slot);
            self.work();
        }
        is_less
    }

    /// Has a thread do what there is to do, unless one is at it.
    fn work(&self) {
        let (Some(path), Some(wake)) = (&self.path, &self.wake) else {
            return;
        };
        if std::mem::replace(&mut lock(&self.writer.slot).writing, true) {
            return;
        }
        let (path, wake, writer) = (path.clone(), wake.clone(), Arc::clone(&self.writer));
        if start("undo", move || writer.work(&path, &wake)).is_none() {
            lock(&self.writer.slot).writing = false;
        }
    }

    /// Before the end: takes in and writes what is left, and waits for it, though not longer
    /// than a disk that still answers needs.
    pub fn finish(&mut self, stack: &mut Stack) {
        const LONGEST: Duration = Duration::from_secs(5);
        self.pump(stack);
        let writing = |slot: &mut Slot| slot.writing;
        let slot = lock(&self.writer.slot);
        let waited = self.writer.done.wait_timeout_while(slot, LONGEST, writing);
        drop(waited.unwrap_or_else(PoisonError::into_inner));
    }
}

impl Writer {
    fn work(&self, path: &Path, wake: &Wake) {
        loop {
            let mut slot = lock(&self.slot);
            let (next, looks) = (slot.next.take(), std::mem::take(&mut slot.stirred));
            if next.is_none() && !looks {
                slot.writing = false;
                drop(slot);
                self.done.notify_all();
                return;
            }
            let (gone, seen) = (std::mem::take(&mut slot.gone), slot.seen);
            drop(slot);
            let (seen, news) = match next {
                // Without it Undo ends with this run, as it did before it could be kept. There
                // is nothing the person could do about it now, and the next change tries again.
                Some(lists) => write(path, lists, &gone).unwrap_or_else(|_| {
                    lock(&self.slot).gone.splice(0..0, gone);
                    (seen, HashSet::new())
                }),
                None => look(path, seen),
            };
            let mut slot = lock(&self.slot);
            slot.seen = seen;
            let is_news = !news.is_empty();
            slot.news.extend(news);
            drop(slot);
            if is_news {
                wake.wake();
            }
        }
    }
}

/// What windows took out of the lists of the file, when it is not the one that was `seen`.
fn look(path: &Path, seen: Stamp) -> (Stamp, HashSet<u64>) {
    let stamp = Stamp::of(path);
    if stamp == seen {
        return (seen, HashSet::new());
    }
    let gone = match load_json::<Saved>(path) {
        Loaded::Read(saved) => saved.gone,
        Loaded::Missing | Loaded::Damaged(..) => Vec::new(),
    };
    (stamp, gone.into_iter().collect())
}

/// Puts the lists of this window among those of the others, without what is `gone` here or
/// there. Returns which of its changes others took out.
fn write(path: &Path, mine: Lists, gone: &[u64]) -> io::Result<(Stamp, HashSet<u64>)> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(folder)?;
    let _turn = turn(folder);
    let there = match load_json::<Saved>(path) {
        Loaded::Read(saved) => saved,
        // What cannot be read may be what another window wrote.
        Loaded::Missing if path.exists() => return Err(io::ErrorKind::PermissionDenied.into()),
        Loaded::Damaged(Err(error), _) => return Err(error),
        Loaded::Missing | Loaded::Damaged(..) => Saved::default(),
    };
    let mut all_gone = there.gone;
    let news: HashSet<u64> = all_gone.iter().copied().collect();
    all_gone.extend(gone.iter().filter(|id| !news.contains(id)));
    all_gone.drain(..all_gone.len().saturating_sub(MOST_GONE));
    let out: HashSet<u64> = all_gone.iter().copied().collect();
    let list = |mine: VecDeque<Entry>, theirs: Vec<serde_json::Value>| {
        let theirs = theirs.into_iter().filter_map(entry);
        among(mine, theirs.collect(), &out)
    };
    let undo = list(mine.0, there.undo);
    let redo = list(mine.1, there.redo);
    write_whole(path, &encode(&undo, &redo, &all_gone, MOST_BYTES))?;
    Ok((Stamp::of(path), news))
}

/// `mine` and those of `theirs` that are not among them, each list in its order: after what both
/// have, or else by when they were made. Without those that are `out`.
fn among(
    mine: VecDeque<Entry>,
    mut theirs: VecDeque<Entry>,
    out: &HashSet<u64>,
) -> VecDeque<Entry> {
    let known: HashSet<u64> = mine.iter().map(|entry| entry.id).collect();
    let is_new = |entry: &Entry| !known.contains(&entry.id);
    let mut all = VecDeque::new();
    for own in mine {
        if let Some(at) = theirs.iter().position(|it| it.id == own.id) {
            all.extend(theirs.drain(..=at).filter(is_new));
        } else {
            // The file has whole seconds.
            let at = time::seconds(own.at);
            let before = |it: &Entry| is_new(it) && time::seconds(it.at) <= at;
            let count = theirs.iter().take_while(|it| before(it)).count();
            all.extend(theirs.drain(..count));
        }
        all.push_back(own);
    }
    all.extend(theirs.into_iter().filter(is_new));
    all.retain(|entry| !out.contains(&entry.id));
    all
}

/// The text of the file, of `most` bytes at most: the newest changes that fit. One that names a path
/// which is not text cannot be written as JSON, and stays in this run.
pub(super) fn encode(
    undo: &VecDeque<Entry>,
    redo: &VecDeque<Entry>,
    gone: &[u64],
    most: usize,
) -> Vec<u8> {
    let oldest = time::now() - OLDEST;
    let gone = serde_json::to_string(gone).unwrap_or_else(|_| "[]".to_owned());
    let mut paths = MOST_PATHS;
    let mut used = gone.len() + r#"{"undo":[],"redo":[],"gone":}"#.len();
    let mut list = |entries: &VecDeque<Entry>| {
        let mut lines = Vec::new();
        for entry in entries.iter().rev().take(MOST) {
            let (change, at) = (&entry.change, time::seconds(entry.at));
            // Not how each was left as well: a change is not to be forgotten for that.
            let Some(left) = paths.checked_sub(change.kind.paths()) else {
                break;
            };
            if at < oldest {
                break;
            }
            let mut line = Line {
                id: Some(entry.id),
                at,
                label: change.label.clone(),
                kind: change.kind.clone(),
                made: entry.made.clone(),
                left: change.left.clone(),
            };
            let mut text = serde_json::to_string(&line).unwrap_or_default();
            // How each was left leaves half of what is free to older ones.
            if text.len() > most.saturating_sub(used) / 2 && !line.left.is_empty() {
                line.left.clear();
                text = serde_json::to_string(&line).unwrap_or_default();
            }
            if text.is_empty() {
                continue;
            }
            // Undo of an older one could take what this one brought for what that one was about.
            if used + text.len() >= most {
                break;
            }
            (paths, used) = (left, used + text.len() + 1);
            lines.push(text);
        }
        lines.reverse();
        lines.join(",")
    };
    let (undo, redo) = (list(undo), list(redo));
    format!(r#"{{"undo":[{undo}],"redo":[{redo}],"gone":{gone}}}"#).into_bytes()
}

/// The change that the file has as `value`; `None` when it cannot be understood.
fn entry(value: serde_json::Value) -> Option<Entry> {
    // Without a number it has the same one for every window that reads it.
    let own = || {
        let mut hasher = DefaultHasher::new();
        value.to_string().hash(&mut hasher);
        hasher.finish()
    };
    let id = value.get("id").and_then(serde_json::Value::as_u64);
    let id = id.unwrap_or_else(own);
    let line: Line = serde_json::from_value(value).ok()?;
    let change = Change {
        label: line.label,
        kind: line.kind,
        left: line.left,
    };
    // The file has whole seconds, and what the change put in the trash went there within the last
    // of them, which may be at its very end.
    let at = time::from_seconds(line.at) + (Duration::from_secs(1) - Duration::from_nanos(1));
    let mut entry = Entry::new(change, at);
    (entry.id, entry.made) = (id, line.made);
    Some(entry)
}

fn read(path: &Path, trash: &Trash) -> Lists {
    let saved = match load_json::<Saved>(path) {
        Loaded::Read(saved) => saved,
        Loaded::Missing | Loaded::Damaged(..) => return Lists::default(),
    };
    let oldest = time::now() - OLDEST;
    // The lists are most often empty, and reading the trash is not free.
    let trashed = if saved.undo.is_empty() && saved.redo.is_empty() {
        Index::default()
    } else {
        trash.index()
    };
    let list = |values: Vec<serde_json::Value>, undo: bool| {
        let entries = values.into_iter().rev().filter_map(entry);
        let live = entries.filter(|entry| {
            time::seconds(entry.at) >= oldest && alive(&entry.change.kind, undo, &trashed)
        });
        let mut entries: VecDeque<Entry> = live.take(MOST).collect();
        entries.make_contiguous().reverse();
        entries
    };
    (list(saved.undo, true), list(saved.redo, false))
}

/// Whether Undo, or Redo, still has something to act on: at least one of the paths it would move,
/// take away or bring back is where it would look for it.
fn alive(kind: &Kind, undo: bool, trash: &Index) -> bool {
    let here = |path: &PathBuf| std::fs::symlink_metadata(path).is_ok();
    // Undo takes away what is here; Redo brings it back from the trash. What a change threw away
    // is the other way round.
    let made = |paths: &[PathBuf], undo: bool| {
        let there = |path| if undo { here(path) } else { trash.has(path) };
        paths.iter().any(there)
    };
    match kind {
        Kind::Rename(pairs)
        | Kind::Move(pairs)
        | Kind::Sorted(pairs, _)
        | Kind::MovedOver(pairs, _) => {
            let mut now = pairs.iter().map(|(from, to)| if undo { to } else { from });
            now.any(here)
        }
        Kind::Merged(pairs, _, folders) => {
            let mut now = pairs.iter().map(|(from, to)| if undo { to } else { from });
            now.any(here) || folders.iter().any(|(path, _)| here(path) != undo)
        }
        Kind::Created(paths) | Kind::Copied(paths, _) | Kind::Restored(paths, ..) => {
            made(paths, undo)
        }
        Kind::Synced(paths, _, removed) => made(paths, undo) || made(removed, !undo),
        Kind::Trashed(paths) => made(paths, !undo),
        Kind::Replaced(paths) => paths.iter().any(|path| here(path) && trash.has(path)),
        Kind::Tagged(files) => files.iter().any(|(path, ..)| here(path)),
        Kind::Permitted(files) => files.iter().any(|(path, ..)| here(path)),
    }
}
