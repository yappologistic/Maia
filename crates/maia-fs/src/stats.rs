//! How much is in a folder, all the way down: bytes, files and folders. Worked out off the frame,
//! for the folders that are looked at.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockWriteGuard};

use maia_base::Wake;
use maia_base::folder::{Id, Kind};
use maia_base::work::{Cancel, Pool, lock};

use crate::walk::{Folder, Options, on_virtual, walk};

/// Folders whose totals are kept; past it all are forgotten and worked out again as asked.
const MOST: usize = 200_000;
/// What a file has to miss on the disk for that to be said, in bytes.
const AWAY: u64 = 1024 * 1024;

/// What is in a folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Total {
    /// Lengths of the files added up, a file with several names once.
    pub size: u64,
    /// How much of that is not on the disk: content that a service on the network keeps, and holes.
    /// Only of files that miss a good part, as what the disk says of a small one means little.
    pub away: u64,
    /// Files at any depth.
    pub files: u64,
    /// Folders at any depth.
    pub folders: u64,
}

impl std::ops::AddAssign for Total {
    fn add_assign(&mut self, other: Self) {
        self.size += other.size;
        self.away += other.away;
        self.files += other.files;
        self.folders += other.folders;
    }
}

/// Files with several names met so far.
type Seen = Mutex<HashSet<Id>>;

/// Adds up a folder, and each folder directly in it on the way: that is where one goes next.
/// Other disks mounted below are not counted.
pub fn count(root: &Path, threads: usize, cancel: &Cancel) -> (Total, Vec<(PathBuf, Total)>) {
    if on_virtual(root) {
        return (Total::default(), Vec::new());
    }
    let seen = Seen::default();
    let children: Mutex<Vec<PathBuf>> = Mutex::default();
    let options = Options {
        hidden: true,
        other_disks: false,
        threads,
    };
    // Each thread adds up by child; what is passed down is the child's number, 0 for the root.
    let parts = walk(
        root,
        &options,
        cancel,
        0,
        |folder, &child: &usize, sums: &mut Vec<Total>| {
            let child = if folder.depth == 1 {
                let mut children = lock(&children);
                children.push(folder.path.to_path_buf());
                children.len()
            } else {
                child
            };
            if sums.len() <= child {
                sums.resize(child + 1, Total::default());
            }
            if let Some(sum) = sums.get_mut(child) {
                *sum += own(folder, &seen);
            }
            child
        },
    );
    let mut sums = Vec::new();
    for part in parts.unwrap_or_default() {
        if part.len() > sums.len() {
            sums.resize(part.len(), Total::default());
        }
        for (sum, part) in sums.iter_mut().zip(part) {
            *sum += part;
        }
    }
    let mut total = Total::default();
    for sum in &sums {
        total += *sum;
    }
    let children = children
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    (
        total,
        children.into_iter().zip(sums.into_iter().skip(1)).collect(),
    )
}

/// What is directly in one folder.
fn own(folder: &Folder<'_>, seen: &Seen) -> Total {
    let mut sum = Total::default();
    for index in 0..folder.names.len() {
        if folder.names.what(index) == Kind::Folder {
            sum.folders += 1;
            continue;
        }
        let Ok(about) = folder.names.look(folder.open, index) else {
            continue;
        };
        sum.files += 1;
        if about.links == 1 || lock(seen).insert(about.id) {
            sum.size += about.size;
            let away = about.size.saturating_sub(about.used);
            sum.away += if away >= AWAY { away } else { 0 };
        }
    }
    sum
}

/// The totals of folders, as far as they were worked out.
#[derive(Debug)]
pub struct Totals {
    shared: Arc<Shared>,
    pool: Pool,
    waiting: HashSet<PathBuf>,
}

#[derive(Debug)]
struct Shared {
    book: RwLock<Book>,
    /// Folders that were added up, for [`Totals::poll`] to take off its list.
    done: Mutex<Vec<PathBuf>>,
    /// Asked for by those who only read, and not begun yet.
    asked: Mutex<HashSet<PathBuf>>,
    /// Counts the times a total came or was forgotten.
    generation: AtomicU64,
    /// Given to the work under way; a new one takes its place when that is called off.
    cancel: Mutex<Cancel>,
    wake: Wake,
}

/// What is known, and what is being found out.
#[derive(Debug, Default)]
struct Book {
    /// With whether it still holds: one that changed is shown until the new one is there.
    totals: HashMap<PathBuf, (Total, bool)>,
    /// Those of them that were not counted here: whoever listed the folder said them.
    given: HashSet<PathBuf>,
    /// The counts under way, by number.
    counts: HashMap<u64, Count>,
    begun: u64,
}

/// A count under way.
#[derive(Debug)]
struct Count {
    root: PathBuf,
    /// What changed in the root meanwhile: the root itself, or folders directly in it that
    /// something changed in. The count may have been there before.
    changed: HashSet<PathBuf>,
}

impl Book {
    /// Begins to count `root`, under the number this gives.
    fn begin(&mut self, root: PathBuf) -> u64 {
        self.begun += 1;
        let changed = HashSet::new();
        self.counts.insert(self.begun, Count { root, changed });
        self.begun
    }

    /// Takes in what the count of this number came to.
    fn land(&mut self, number: u64, total: Total, children: Vec<(PathBuf, Total)>) {
        let Some(Count { root, changed }) = self.counts.remove(&number) else {
            return;
        };
        self.make_room(children.len());
        for (path, total) in children {
            let holds = !changed.contains(&path);
            self.put(path, total, holds);
        }
        self.put(root, total, changed.is_empty());
    }

    /// Forgets all of them when it would keep too many with `more`.
    fn make_room(&mut self, more: usize) {
        if self.totals.len() + more > MOST {
            self.totals.clear();
            self.given.clear();
        }
    }

    fn put(&mut self, path: PathBuf, total: Total, holds: bool) {
        // One that was counted after the change is better than one from before it.
        if holds || !self.totals.get(&path).is_some_and(|(_, holds)| *holds) {
            self.totals.insert(path, (total, holds));
        }
    }

    /// Something in the folder at `path` changed.
    fn forget(&mut self, path: &Path) {
        for path in path.ancestors() {
            if let Some((_, holds)) = self.totals.get_mut(path) {
                *holds = false;
            }
        }
        for Count { root, changed } in self.counts.values_mut() {
            if let Ok(below) = path.strip_prefix(&*root) {
                let child = below.components().next();
                changed.insert(child.map_or_else(|| root.clone(), |child| root.join(child)));
            }
        }
    }
}

impl Shared {
    fn get(&self, path: &Path) -> Option<(Total, bool)> {
        let book = self.book.read().unwrap_or_else(PoisonError::into_inner);
        book.totals.get(path).copied()
    }

    fn change(&self) -> RwLockWriteGuard<'_, Book> {
        self.book.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has the views that lean on the totals look again.
    fn tell(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.wake.wake();
    }
}

/// What can be asked of [`Totals`] from any thread.
#[derive(Clone, Debug)]
pub struct Known(Arc<Shared>);

impl Known {
    /// The total of the folder at `path`, once worked out.
    pub fn get(&self, path: &Path) -> Option<Total> {
        self.0.get(path).map(|(total, _)| total)
    }

    /// The same, unless something in there has changed since.
    pub fn holding(&self, path: &Path) -> Option<Total> {
        let known = self.0.get(path).filter(|(_, holds)| *holds);
        known.map(|(total, _)| total)
    }

    /// The same as [`get`](Self::get). One that is not known is worked out from the next [`Totals::poll`] on.
    pub fn ask(&self, path: &Path) -> Option<Total> {
        let known = self.0.get(path);
        if !known.is_some_and(|(_, holds)| holds) {
            let mut asked = lock(&self.0.asked);
            let is_first = asked.is_empty();
            asked.insert(path.to_path_buf());
            drop(asked);
            if is_first {
                self.0.wake.wake();
            }
        }
        known.map(|(total, _)| total)
    }

    /// Takes in the totals of folders that are on no disk, such as those in an archive.
    pub fn told(&self, totals: Vec<(PathBuf, Total)>) {
        if totals.is_empty() {
            return;
        }
        let mut book = self.0.change();
        book.make_room(totals.len());
        for (path, total) in totals {
            book.given.insert(path.clone());
            book.put(path, total, true);
        }
        drop(book);
        self.0.tell();
    }

    /// The same as [`holding`](Self::holding), and only if it was [`told`](Self::told) and not
    /// counted.
    pub fn given(&self, path: &Path) -> Option<Total> {
        let book = self.0.book.read().unwrap_or_else(PoisonError::into_inner);
        let (total, holds) = *book.totals.get(path)?;
        (holds && book.given.contains(path)).then_some(total)
    }

    /// Changes whenever a total came or was forgotten.
    pub fn generation(&self) -> u64 {
        self.0.generation.load(Ordering::Relaxed)
    }
}

/// A folder that is added up. It is done with when this goes, whatever happens on the way.
struct Work {
    shared: Arc<Shared>,
    path: PathBuf,
    cancel: Cancel,
}

impl Work {
    fn run(&self) {
        if self.cancel.is_cancelled() {
            return;
        }
        // Before the first look: whatever changes from here on may be missed.
        let number = self.shared.change().begin(self.path.clone());
        let (total, children) = count(&self.path, 3, &self.cancel);
        let mut book = self.shared.change();
        if self.cancel.is_cancelled() {
            book.counts.remove(&number);
        } else {
            book.land(number, total, children);
        }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let mut done = lock(&self.shared.done);
        // Nobody waits for what was called off, or for newer work.
        if self.cancel.is_cancelled() {
            return;
        }
        done.push(std::mem::take(&mut self.path));
        drop(done);
        self.shared.tell();
    }
}

impl Totals {
    /// None yet.
    pub fn new(wake: Wake) -> Self {
        let shared = Shared {
            book: RwLock::default(),
            done: Mutex::default(),
            asked: Mutex::default(),
            generation: AtomicU64::new(0),
            cancel: Mutex::default(),
            wake,
        };
        // Two at a time, so that one huge folder does not hold up the small ones.
        Self {
            shared: Arc::new(shared),
            pool: Pool::new("sizes", 2),
            waiting: HashSet::new(),
        }
    }

    /// To ask with, from any thread.
    pub fn known(&self) -> Known {
        Known(Arc::clone(&self.shared))
    }

    /// The total of the folder at `path`, once worked out.
    pub fn get(&self, path: &Path) -> Option<Total> {
        self.shared.get(path).map(|(total, _)| total)
    }

    /// Whether the total of `path` is being worked out, or about to be.
    pub fn is_counting(&self, path: &Path) -> bool {
        self.waiting.contains(path)
    }

    /// Has the total of `path` worked out, unless it is known or under way.
    pub fn want(&mut self, path: &Path) {
        let known = self.shared.get(path).is_some_and(|(_, holds)| holds);
        if known || !self.waiting.insert(path.to_path_buf()) {
            return;
        }
        let work = Work {
            shared: Arc::clone(&self.shared),
            path: path.to_path_buf(),
            cancel: lock(&self.shared.cancel).clone(),
        };
        self.pool.run(move || work.run());
    }

    /// Begins what was asked for. Whether totals came since the last call.
    pub fn poll(&mut self) -> bool {
        // What is done first: one of these may be asked for again already.
        let done = std::mem::take(&mut *lock(&self.shared.done));
        for path in &done {
            self.waiting.remove(path);
        }
        let asked = std::mem::take(&mut *lock(&self.shared.asked));
        for path in &asked {
            self.want(path);
        }
        !done.is_empty()
    }

    /// Whether nothing is being worked out.
    pub fn is_idle(&self) -> bool {
        self.waiting.is_empty() && lock(&self.shared.asked).is_empty()
    }

    /// Drops what is waiting or under way: the folder it was for is no longer shown.
    pub fn stop(&mut self) {
        let mut cancel = lock(&self.shared.cancel);
        cancel.cancel();
        *cancel = Cancel::new();
        drop(cancel);
        self.pool.clear();
        self.waiting.clear();
        lock(&self.shared.done).clear();
        // Others may have waited for a folder too, and ask again.
        self.shared.tell();
    }

    /// Something in `path` changed: its total and those of the folders above it
    /// are worked out again when they are next asked for.
    pub fn forget(&mut self, path: &Path) {
        self.shared.change().forget(path);
        self.shared.generation.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, Instant};

    fn total(size: u64) -> Total {
        Total {
            size,
            ..Total::default()
        }
    }

    #[test]
    fn what_changed_while_it_was_counted_does_not_hold() {
        let at = |path: &str| Path::new("/top").join(path);
        let mut book = Book::default();
        let both = || vec![(at("a"), total(1)), (at("b"), total(2))];
        let number = book.begin(at(""));
        book.forget(&at("a/below"));
        // The one that changed was counted by itself since.
        let own = book.begin(at("a"));
        book.land(own, total(5), Vec::new());
        book.land(number, total(3), both());
        assert_eq!(book.totals[&at("a")], (total(5), true));
        assert_eq!(book.totals[&at("b")], (total(2), true));
        assert_eq!(book.totals[&at("")], (total(3), false));
        // Without that it is known, and known to be old.
        book.totals.clear();
        let number = book.begin(at(""));
        book.forget(&at("a"));
        book.land(number, total(3), both());
        assert_eq!(book.totals[&at("a")], (total(1), false));
        // A change in the folder itself is none of what the folders in it hold.
        let number = book.begin(at(""));
        book.forget(&at(""));
        book.land(number, total(3), both());
        assert_eq!(book.totals[&at("a")], (total(1), true));
        assert_eq!(book.totals[&at("")], (total(3), false));
        assert!(book.counts.is_empty());
    }

    #[test]
    fn one_asked_for_again_before_anybody_took_it_in_is_counted_again() {
        let folder = maia_testkit::TempFolder::new();
        let root = folder.path();
        let mut totals = Totals::new(Wake::none());
        let known = totals.known();
        totals.want(root);
        let begun = Instant::now();
        while known.generation() == 0 {
            assert!(begun.elapsed() < Duration::from_secs(5), "never counted");
        }
        fs::write(root.join("more"), vec![0; 7]).unwrap();
        totals.forget(root);
        known.ask(root);
        while known.holding(root)
            != Some(Total {
                files: 1,
                ..total(7)
            })
        {
            assert!(begun.elapsed() < Duration::from_secs(5), "never again");
            totals.poll();
        }
    }

    #[test]
    fn what_others_worked_out_comes_at_once_and_is_not_kept_without_end() {
        let totals = Totals::new(Wake::none());
        let known = totals.known();
        let of = |archive: usize| {
            let folder = move |at: usize| PathBuf::from(format!("/{archive}.zip/{at}"));
            (0..MOST / 2).map(folder)
        };
        for archive in 1..=3 {
            known.told(of(archive).map(|path| (path, total(1))).collect());
            assert_eq!(known.generation(), archive as u64, "told of once");
            assert!(of(archive).all(|path| known.holding(&path) == Some(total(1))));
        }
        assert!(known.0.change().totals.len() <= MOST);
    }

    #[test]
    fn who_waited_for_a_folder_that_was_dropped_hears_of_it() {
        let mut totals = Totals::new(Wake::none());
        let before = totals.known().generation();
        totals.stop();
        assert!(totals.known().generation() > before);
    }

    /// A disk image of a hundred gigabytes, or a file that is only in the cloud: as long as it says,
    /// and hardly there.
    #[test]
    fn what_is_not_on_the_disk_is_told_apart() {
        let folder = maia_testkit::TempFolder::new();
        let root = folder.path();
        fs::create_dir(root.join("a")).unwrap();
        fs::write(root.join("a/whole"), vec![1; 3_000_000]).unwrap();
        let image = fs::File::create(root.join("a/image")).unwrap();
        image.set_len(400_000_000).unwrap();
        drop(image);
        let used = used(&root.join("a/image"));
        let (total, _) = count(root, 1, &Cancel::new());
        assert_eq!(total.size, 403_000_000);
        // Not every disk leaves room out.
        assert_eq!(total.away, 400_000_000 - used.min(400_000_000));
    }

    fn used(path: &Path) -> u64 {
        maia_base::folder::About::of(&fs::File::open(path).unwrap())
            .unwrap()
            .used
    }

    #[test]
    fn everything_counts_once() {
        let folder = maia_testkit::TempFolder::new();
        let root = folder.path().to_path_buf();
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/b/x"), vec![0; 100]).unwrap();
        fs::write(root.join("y"), vec![0; 10]).unwrap();
        fs::hard_link(root.join("y"), root.join("a/again")).unwrap();
        let round = root.join("a/b/round");
        let is_linked = maia_testkit::link(&root, &round);
        let link = fs::symlink_metadata(&round).map_or(0, |about| about.len());
        let (total, children) = count(&root, 1, &Cancel::new());
        assert_eq!(
            total,
            Total {
                size: 110 + link,
                files: 3 + u64::from(is_linked),
                folders: 2,
                away: 0,
            }
        );
        assert_eq!(children.len(), 1);
        assert_eq!(
            (children[0].0.as_path(), children[0].1.files),
            (&*root.join("a"), 2 + u64::from(is_linked))
        );

        let mut totals = Totals::new(Wake::none());
        totals.want(&root);
        while !totals.poll() {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(totals.is_idle());
        assert_eq!(
            (totals.get(&root), totals.get(&root.join("a")).is_some()),
            (Some(total), true)
        );
        // What changed is still shown, until someone asks and the new sum is there.
        fs::write(root.join("a/b/more"), vec![0; 7]).unwrap();
        let before = totals.known().generation();
        totals.forget(&root.join("a/b"));
        assert_ne!(totals.known().generation(), before);
        assert_eq!(totals.known().ask(&root), Some(total));
        while !totals.poll() {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(totals.get(&root).unwrap().size, total.size + 7);
    }
}
