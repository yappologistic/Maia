//! What a folder's space is used for: everything in it with its size, the biggest first, and the
//! shares as a ring or as a map.
//!
//! The folder is read on a thread. The sizes of the folders in it are those of
//! [`maia_fs::stats::Totals`], which the listing shows too, and come in as they are added up.
//! Once all are there they are kept for the next time, so that a count on a later day can say
//! what grew.

mod map;
mod ring;

use std::cmp::Reverse;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use maia_base::folder::{Folder, Kind, Names};
use maia_base::names::natural;
use maia_base::work::start;
use maia_base::{Wake, time};
use maia_fs::stats::Totals;

use crate::disks;
use crate::growth::{self, MOST_ITEMS, Reading};
pub use map::Area;
pub use ring::{Key, Ring, Slice, percent};

/// While sizes come in, the list is put in order again this often at most: rows that never stand
/// still can't be read.
const CALM: Duration = Duration::from_millis(250);

/// The files that keep what was counted.
#[derive(Clone, Debug)]
pub struct Books {
    /// The sizes in each folder, of [`growth`].
    pub growth: PathBuf,
    /// How full the disks were, of [`disks`].
    pub disks: PathBuf,
}

/// Something in the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Its name.
    pub name: OsString,
    /// Whether it is a folder that can be entered. A link to one is not.
    pub folder: bool,
    /// Its bytes; `None` for a folder that is not added up yet.
    pub size: Option<u64>,
}

/// What a thread read of a folder.
struct Read {
    folder: PathBuf,
    items: Vec<Item>,
    disk: Option<(u64, u64)>,
    before: Option<Reading>,
}

/// The contents of a folder by size.
pub struct Space {
    root: PathBuf,
    folder: PathBuf,
    books: Books,
    wake: Wake,
    reading: Option<Receiver<Read>>,
    /// The folder stands for the disk it is on, whose top is shown once it is found.
    climbs: bool,
    disk: Option<(u64, u64)>,
    disk_again: Option<Receiver<Option<(u64, u64)>>>,
    before: Option<Reading>,
    items: Vec<Item>,
    order: Vec<usize>,
    /// Folders without a size.
    waiting: Vec<usize>,
    asked: bool,
    kept: bool,
    unsorted: bool,
    sorted: Instant,
    by_change: bool,
    cursor: usize,
    /// Someone put the cursor where it is, so it stays with its item. Until then it stays on the
    /// first row, the biggest.
    moved: bool,
    /// Where the cursor goes once the folder is read.
    wanted: Option<OsString>,
    checked: HashSet<OsString>,
    /// The shares when the list was last put in order.
    ring: Ring,
    /// The most that one item takes, or took on the day changes are told against.
    peak: u64,
}

impl Space {
    /// Starts with what is in `folder`.
    pub fn start(folder: PathBuf, books: Books, wake: Wake) -> Self {
        Self::new(folder, books, wake, false)
    }

    /// Starts with the whole disk that `folder` is on.
    pub fn start_on_disk(folder: PathBuf, books: Books, wake: Wake) -> Self {
        Self::new(folder, books, wake, true)
    }

    fn new(folder: PathBuf, books: Books, wake: Wake, climbs: bool) -> Self {
        let mut space = Self {
            root: folder.clone(),
            folder: PathBuf::new(),
            books,
            wake,
            reading: None,
            climbs,
            disk: None,
            disk_again: None,
            before: None,
            items: Vec::new(),
            order: Vec::new(),
            waiting: Vec::new(),
            asked: false,
            kept: false,
            unsorted: false,
            sorted: Instant::now(),
            by_change: false,
            cursor: 0,
            moved: false,
            wanted: None,
            checked: HashSet::new(),
            ring: Ring::default(),
            peak: 0,
        };
        space.go(folder, None);
        space
    }

    fn go(&mut self, folder: PathBuf, wanted: Option<OsString>) {
        let (tell, reading) = channel();
        let (wake, books, climbs) = (self.wake.clone(), self.books.clone(), self.climbs);
        let from = folder.clone();
        // All of this waits when the disk is a share that no longer answers.
        start("space used", move || {
            let folder = if climbs { disks::top(&from) } else { from };
            let read = Read {
                items: read(&folder).unwrap_or_default(),
                disk: disks::look(&books.disks, &folder),
                before: growth::earlier(&books.growth, &folder, time::local_day(time::now())),
                folder,
            };
            if tell.send(read).is_ok() {
                wake.wake();
            }
        });
        self.folder = folder;
        self.reading = Some(reading);
        self.before = None;
        self.items.clear();
        self.order.clear();
        self.waiting.clear();
        self.checked.clear();
        self.ring = Ring::default();
        self.cursor = 0;
        self.moved = wanted.is_some();
        self.wanted = wanted;
        self.asked = false;
        self.kept = false;
    }

    /// Takes in what is new. With `totals` it asks for the folders' sizes; without, as long as
    /// only [`FreeUp`](crate::free_up::FreeUp) is shown, nothing is added up. True when something
    /// changed.
    pub fn poll(&mut self, totals: Option<&mut Totals>) -> bool {
        let mut changed = false;
        if let Some(read) = self.reading.as_ref().and_then(|new| new.try_recv().ok()) {
            self.take(read);
            changed = true;
        }
        if let Some(disk) = self.disk_again.as_ref().and_then(|new| new.try_recv().ok()) {
            self.disk_again = None;
            self.disk = disk.or(self.disk);
            changed = true;
        }
        if let Some(totals) = totals
            && self.reading.is_none()
        {
            changed |= self.add_up(totals);
        }
        if self.unsorted && (self.waiting.is_empty() || self.sorted.elapsed() >= CALM) {
            self.sort();
            changed = true;
        }
        changed
    }

    fn take(&mut self, read: Read) {
        self.reading = None;
        if std::mem::take(&mut self.climbs) {
            self.root.clone_from(&read.folder);
        }
        self.folder = read.folder;
        self.items = read.items;
        self.disk = read.disk;
        self.before = read.before;
        self.waiting = (0..self.items.len())
            .filter(|&at| self.items.get(at).is_some_and(|item| item.size.is_none()))
            .collect();
        self.sort();
        if let Some(wanted) = self.wanted.take() {
            self.put_cursor_on(&wanted);
        }
    }

    fn add_up(&mut self, totals: &mut Totals) -> bool {
        // One from before that something changed in since is not taken. One that was asked for
        // here is, or a folder that changes all the time would never have a size.
        let is_first = !std::mem::replace(&mut self.asked, true);
        let before = self.waiting.len();
        let (items, folder) = (&mut self.items, &self.folder);
        self.waiting.retain(|&at| {
            let Some(item) = items.get_mut(at) else {
                return false;
            };
            let path = folder.join(&item.name);
            let total = if is_first {
                totals.known().holding(&path)
            } else {
                totals.get(&path).filter(|_| !totals.is_counting(&path))
            };
            item.size = total.map(|total| total.size);
            if item.size.is_none() {
                // Again when it was forgotten since, because something in it changed.
                totals.want(&path);
            }
            item.size.is_none()
        });
        let came = self.waiting.len() != before;
        self.unsorted |= came;
        if self.waiting.is_empty() && !self.kept {
            self.kept = true;
            self.keep();
        }
        came
    }

    /// Keeps the sizes for a later day.
    fn keep(&self) {
        if self.items.is_empty() || self.items.len() > MOST_ITEMS {
            return;
        }
        let now = time::now();
        let sizes = self.items.iter();
        let reading = Reading {
            day: time::local_day(now),
            at: now,
            folder: self.folder.clone(),
            sizes: sizes
                .filter_map(|item| Some((item.name.clone(), item.size?)))
                .collect(),
        };
        let book = self.books.growth.clone();
        start("space readings", move || {
            // Losing a reading costs a comparison some day.
            let _ = growth::note(&book, &reading);
        });
    }

    /// The biggest first, or what grew most; those without a size last. Equal ones by name.
    fn sort(&mut self) {
        let on = self
            .current()
            .filter(|_| self.moved)
            .map(|item| item.name.clone());
        let by_change = self.by_change && self.before.is_some();
        let key = |item: &Item| {
            if by_change {
                self.change(item)
            } else {
                item.size
                    .map(|size| i64::try_from(size).unwrap_or(i64::MAX))
            }
        };
        let keys: Vec<Option<i64>> = self.items.iter().map(key).collect();
        let name = |at: usize| {
            self.items
                .get(at)
                .map_or(&[][..], |item| item.name.as_encoded_bytes())
        };
        let mut order: Vec<usize> = (0..self.items.len()).collect();
        order.sort_by(|&a, &b| {
            // None is less than any size, so it comes last.
            let key = |at: usize| Reverse(keys.get(at).copied().flatten());
            key(a).cmp(&key(b)).then_with(|| natural(name(a), name(b)))
        });
        self.order = order;
        self.ring = Ring::new(&self.by_size());
        self.peak = self
            .items
            .iter()
            .map(|item| self.most(item))
            .max()
            .unwrap_or(0);
        self.unsorted = false;
        self.sorted = Instant::now();
        if let Some(on) = on {
            self.put_cursor_on(&on);
        }
    }

    fn put_cursor_on(&mut self, name: &OsStr) {
        let found = |&at: &usize| self.items.get(at).is_some_and(|item| item.name == name);
        self.cursor = self.order.iter().position(found).unwrap_or(0);
    }

    /// When to call [`poll`](Self::poll) again even if no wake comes: sizes came, and the list
    /// stands still for a moment before it is put in order.
    pub fn due(&self) -> Option<Duration> {
        self.unsorted
            .then(|| CALM.saturating_sub(self.sorted.elapsed()))
    }

    /// Where it was started: [`up`](Self::up) goes no higher.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The folder shown.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// How many rows there are.
    pub fn count(&self) -> usize {
        self.order.len()
    }

    /// What is in a row.
    pub fn row(&self, row: usize) -> Option<&Item> {
        self.items.get(*self.order.get(row)?)
    }

    /// Where an item is.
    pub fn path(&self, item: &Item) -> PathBuf {
        self.folder.join(&item.name)
    }

    /// The item someone put the cursor on, for what is to stand out only then.
    pub fn chosen(&self) -> Option<usize> {
        self.moved.then_some(self.cursor)
    }

    /// The row with the cursor.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// What is under the cursor.
    pub fn current(&self) -> Option<&Item> {
        self.row(self.cursor)
    }

    /// Puts the cursor on a row, or the last one.
    pub fn select(&mut self, row: usize) {
        self.cursor = row.min(self.order.len().saturating_sub(1));
        self.moved = true;
    }

    /// Goes into the folder in a row. False when that is none.
    pub fn enter(&mut self, row: usize) -> bool {
        let Some(item) = self.row(row).filter(|item| item.folder) else {
            return false;
        };
        self.go(self.path(item), None);
        true
    }

    /// Goes to the folder above, with the cursor on the one it left. False at the
    /// [`root`](Self::root).
    pub fn up(&mut self) -> bool {
        if self.folder == self.root || self.climbs {
            return false;
        }
        let Some(above) = self.folder.parent().map(Path::to_path_buf) else {
            return false;
        };
        let left = self.folder.file_name().map(OsStr::to_owned);
        self.go(above, left);
        true
    }

    /// Whether the folder is still being read, and nothing is known of what is in it.
    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    /// Bytes added up so far.
    pub fn total(&self) -> u64 {
        self.items
            .iter()
            .filter_map(|item| item.size)
            .fold(0, u64::saturating_add)
    }

    /// Whether sizes are still missing.
    pub fn is_counting(&self) -> bool {
        self.reading.is_some() || !self.waiting.is_empty()
    }

    /// The size of the disk and how much of it is free, once read.
    pub fn disk(&self) -> Option<(u64, u64)> {
        self.disk
    }

    /// Looks at the disk again, once something was deleted.
    pub fn look_at_disk(&mut self) {
        let (tell, again) = channel();
        let (folder, wake) = (self.folder.clone(), self.wake.clone());
        let book = self.books.disks.clone();
        start("space used disk", move || {
            if tell.send(disks::look(&book, &folder)).is_ok() {
                wake.wake();
            }
        });
        self.disk_again = Some(again);
    }

    /// The sizes of an earlier day that changes are told against.
    pub fn before(&self) -> Option<&Reading> {
        self.before.as_ref()
    }

    /// How much an item grew since then: all of it when it is new. `None` when there is nothing to
    /// compare.
    pub fn change(&self, item: &Item) -> Option<i64> {
        let now = i64::try_from(item.size?).ok()?;
        now.checked_sub_unsigned(self.earlier(item)?)
    }

    /// Whether what grew most comes first.
    pub fn is_by_change(&self) -> bool {
        self.by_change
    }

    /// Puts what grew most first, or the biggest. Without an earlier reading it is the biggest.
    pub fn sort_by_change(&mut self, by_change: bool) {
        self.by_change = by_change;
        self.sort();
    }

    /// Whether an item is checked.
    pub fn is_checked(&self, item: &Item) -> bool {
        self.checked.contains(&item.name)
    }

    /// Checks the item in a row, or clears it.
    pub fn toggle(&mut self, row: usize) {
        if let Some(name) = self.row(row).map(|item| item.name.clone())
            && !self.checked.remove(&name)
        {
            self.checked.insert(name);
        }
    }

    /// How many items are checked, and their bytes as far as they are known.
    pub fn checked(&self) -> (usize, u64) {
        let checked = self.items.iter().filter(|item| self.is_checked(item));
        let size = checked
            .filter_map(|item| item.size)
            .fold(0, u64::saturating_add);
        (self.checked.len(), size)
    }

    /// Takes the checked items off the list, because they go to the trash now, and gives their
    /// paths.
    pub fn take_checked(&mut self) -> Vec<PathBuf> {
        let checked = std::mem::take(&mut self.checked);
        let on = self.current().map(|item| item.name.clone());
        let row = self.cursor;
        let (gone, items) = std::mem::take(&mut self.items)
            .into_iter()
            .partition(|item| checked.contains(&item.name));
        self.items = items;
        self.waiting = (0..self.items.len())
            .filter(|&at| self.items.get(at).is_some_and(|item| item.size.is_none()))
            .collect();
        self.sort();
        let kept = on.filter(|on| !checked.contains(on));
        match kept {
            Some(on) => self.put_cursor_on(&on),
            None => self.cursor = row.min(self.order.len().saturating_sub(1)),
        }
        let gone: Vec<Item> = gone;
        gone.iter().map(|item| self.path(item)).collect()
    }

    /// What an item took then or takes now, whichever is more.
    fn most(&self, item: &Item) -> u64 {
        item.size.unwrap_or(0).max(self.earlier(item).unwrap_or(0))
    }

    /// What an item took on the day that changes are told against.
    pub fn earlier(&self, item: &Item) -> Option<u64> {
        let before = self.before.as_ref()?;
        Some(before.sizes.get(&item.name).copied().unwrap_or(0))
    }

    /// The most that one item takes or took: how far a bar that compares them goes.
    pub fn peak(&self) -> u64 {
        self.peak
    }

    /// The shares of the biggest as a ring, the biggest first however the list is sorted.
    pub fn ring(&self) -> &Ring {
        &self.ring
    }

    /// Everything laid out in `area`, each with room for its share, the biggest first. The key of
    /// each block is its row.
    pub fn map(&self, area: Area) -> Vec<(Key, Area)> {
        map::lay_out(&self.by_size(), area)
    }

    /// The rows with their sizes, as far as they are known, the biggest first.
    fn by_size(&self) -> Vec<(usize, u64)> {
        let mut sizes: Vec<(usize, u64)> = self
            .order
            .iter()
            .enumerate()
            .filter_map(|(row, &at)| Some((row, self.items.get(at)?.size?)))
            .collect();
        sizes.sort_by_key(|&(_, size)| Reverse(size));
        sizes
    }
}

/// What is in a folder, folders without a size.
fn read(folder: &Path) -> io::Result<Vec<Item>> {
    let open = Folder::open(folder, true)?;
    let mut names = Names::default();
    names.read(&open)?;
    // One that went since has none.
    let size = |at: usize| names.look(&open, at).map_or(0, |about| about.size);
    let item = |at: usize| {
        let folder = names.what(at) == Kind::Folder;
        Item {
            name: names.os(at).to_owned(),
            folder,
            size: (!folder).then(|| size(at)),
        }
    };
    Ok((0..names.len()).map(item).collect())
}

#[cfg(test)]
mod tests;
