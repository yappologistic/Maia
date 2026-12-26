//! Files and folders by name, anywhere below the home folder.
//!
//! The folders are walked once, when the search opens, and their names are held in a few large
//! blocks of text while it is open. A question goes through all of them at once: text search
//! over a block is far quicker than a look at each name, and most names are never looked at.

mod block;

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::folder::Kind;
use maia_base::work::{Cancel, CancelOnDrop, lock, start};
use maia_fs::walk::{Folder, Options, on_virtual, walk};

use crate::parallel;
use block::{Block, Hit, Words};

/// Never entered: what tools make, not what people name.
const SKIPPED: [&[u8]; 6] = [
    b"node_modules",
    b"target",
    b"__pycache__",
    b"venv",
    b"build",
    b"dist",
];
/// The most names held, some 60 bytes each.
const MOST: usize = 5_000_000;
/// A block is handed over with this many names, or after this long when they come slowly: early
/// enough to search what is there, and seldom enough for blocks to be large.
const TOGETHER: usize = 32_768;
const PATIENCE: Duration = Duration::from_millis(100);
/// Matches remembered for the next question. More would take longer to go through than the text.
const REMEMBERED: usize = 20_000;

/// A match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The file or folder.
    pub path: PathBuf,
    /// Whether it is a folder.
    pub folder: bool,
}

#[derive(Debug, Default)]
struct Shared {
    blocks: RwLock<Vec<Arc<Block>>>,
    /// Names in them, counted once they are there.
    count: AtomicUsize,
    done: AtomicBool,
}

/// The last question and everything that matched it. A question that only says more of the same
/// words is answered from those.
#[derive(Debug)]
struct Last {
    words: Vec<String>,
    /// Blocks there were.
    blocks: usize,
    /// Places in each block.
    matches: Vec<Vec<u32>>,
}

/// The names below a folder. Dropping it stops the walk.
#[derive(Debug)]
pub struct Names {
    shared: Arc<Shared>,
    last: Mutex<Option<Last>>,
    _stop: CancelOnDrop,
}

impl Names {
    /// Starts gathering the names below `root`, those of hidden and build folders and of other
    /// file systems left out. `wake` is called now and then while there are more.
    pub fn start(root: PathBuf, wake: Wake) -> Self {
        let shared = Arc::new(Shared::default());
        let cancel = Cancel::new();
        let (theirs, until) = (Arc::clone(&shared), cancel.clone());
        start("names", move || {
            gather(&root, &theirs, &until, &wake);
            theirs.done.store(true, Release);
            wake.wake();
        });
        Self {
            shared,
            last: Mutex::default(),
            _stop: CancelOnDrop(cancel),
        }
    }

    /// Whether more may turn up.
    pub fn walking(&self) -> bool {
        !self.shared.done.load(Acquire)
    }

    /// How many names there are so far. All of them are looked through by a [`find`](Self::find)
    /// that comes after.
    pub fn len(&self) -> usize {
        self.shared.count.load(Acquire)
    }

    /// Whether there are none yet.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The best `limit` matches for `query`, best first. Every word of it is in the name or in
    /// the folders above, one of them at least in the name; the closest and shortest names come
    /// first. A few milliseconds for a million names.
    pub fn find(&self, query: &str, limit: usize) -> Vec<Found> {
        let Some(words) = Words::new(query) else {
            return Vec::new();
        };
        let blocks = self
            .shared
            .blocks
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let mut last = lock(&self.last);
        let known = last
            .take()
            .filter(|last| last.blocks == blocks.len() && words.narrow(&last.words))
            .map(|last| last.matches);
        // Remembering is given up in all blocks together once there are too many.
        let remembered = AtomicUsize::new(0);
        let parts = parallel::map(blocks.len(), 8, &Cancel::new(), |(): &mut (), at| {
            let block = blocks.get(at)?;
            let mut best = Best::new(limit);
            let mut matches = Vec::new();
            let mut keep = |hit: Hit| {
                // Read first: the threads would wait for each other to write it at every match.
                let few = remembered.load(Relaxed) <= REMEMBERED;
                if few && remembered.fetch_add(1, Relaxed) < REMEMBERED {
                    matches.push(hit.place);
                }
                best.add(block, hit);
            };
            match known.as_ref().and_then(|known| known.get(at)) {
                Some(places) => block.search_among(&words, places, &mut keep),
                None => block.search(&words, &mut keep),
            }
            Some((best, matches))
        });
        let mut best = Best::new(limit);
        let mut matches = Vec::with_capacity(parts.len());
        for (at, part) in parts.into_iter().enumerate() {
            let (part, places) = part.flatten().unwrap_or_else(|| (Best::new(0), Vec::new()));
            if let Some(block) = blocks.get(at) {
                part.hits
                    .into_iter()
                    .for_each(|(_, hit)| best.add(block, hit));
            }
            matches.push(places);
        }
        if remembered.into_inner() <= REMEMBERED {
            *last = Some(Last {
                words: words.into_texts(),
                blocks: blocks.len(),
                matches,
            });
        }
        best.hits
            .into_iter()
            .map(|(block, hit)| Found {
                path: block.path(hit.place),
                folder: block.is_folder(hit.place),
            })
            .collect()
    }
}

/// The best few matches seen, in order.
struct Best<'a> {
    hits: Vec<(&'a Block, Hit)>,
    limit: usize,
}

impl<'a> Best<'a> {
    fn new(limit: usize) -> Self {
        Self {
            hits: Vec::new(),
            limit,
        }
    }

    fn add(&mut self, block: &'a Block, hit: Hit) {
        // The better score first; of equal ones the name that sorts first, wherever the walk
        // happened to put it.
        let order = |(other, one): &(&'a Block, Hit)| {
            hit.score
                .cmp(&one.score)
                .then_with(|| other.compare(one.place, block, hit.place))
        };
        let full = self.hits.len() >= self.limit;
        if full
            && self
                .hits
                .last()
                .is_none_or(|last| order(last) != Ordering::Greater)
        {
            return;
        }
        let at = self
            .hits
            .partition_point(|one| order(one) != Ordering::Greater);
        self.hits.insert(at, (block, hit));
        self.hits.truncate(self.limit);
    }
}

/// What one thread of the walk holds before handing it over.
struct Held {
    block: Block,
    since: Instant,
}

impl Default for Held {
    fn default() -> Self {
        Self {
            block: Block::default(),
            since: Instant::now(),
        }
    }
}

fn gather(root: &Path, shared: &Shared, cancel: &Cancel, wake: &Wake) {
    if on_virtual(root) {
        return;
    }
    let options = Options {
        hidden: false,
        other_disks: false,
        threads: 0,
    };
    let hand_over = |held: &mut Held| {
        let mut block = std::mem::take(held).block;
        let new = block.len();
        if new > 0 {
            block.finish();
            shared
                .blocks
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(Arc::new(block));
            shared.count.fetch_add(new, Release);
            wake.wake();
        }
    };
    let walked = AtomicUsize::new(0);
    let visit = |folder: &mut Folder<'_>, (): &(), held: &mut Held| {
        let before = held.block.len();
        held.block.folder(folder.path, folder.below_root());
        for at in 0..folder.names.len() {
            if folder.names.hidden(at) {
                continue;
            }
            let name = folder.names.name(at);
            let is_folder = folder.names.what(at) == Kind::Folder;
            if is_folder && SKIPPED.contains(&name) {
                folder.skip(at);
            }
            held.block.add(name, is_folder);
        }
        let new = held.block.len() - before;
        if walked.fetch_add(new, Relaxed) + new > MOST {
            folder.skip_all();
        }
        if held.block.len() >= TOGETHER || held.since.elapsed() > PATIENCE {
            hand_over(held);
        }
    };
    // A root that can't be read has no names.
    for mut held in walk(root, &options, cancel, (), visit).unwrap_or_default() {
        hand_over(&mut held);
    }
}

#[cfg(test)]
mod tests;
