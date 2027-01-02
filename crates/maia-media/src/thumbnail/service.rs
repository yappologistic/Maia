//! The thumbnails on the screen: which are made next, which are given up on and which are kept.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use maia_base::Wake;
use maia_base::work::{Cancel, Pool, lock, threads};

use super::cache::FAILURE_HOLDS;
use super::make::{Made, Maker};
use crate::colours::Colours;
use crate::pixels::{Pixels, number};

/// Threads that make thumbnails. More would only wait for the disk and for memory together.
const MOST_WORKERS: usize = 4;
/// What the thumbnails of a window may take unless it says otherwise, in bytes of pixels: some
/// five hundred of the usual size, several screens to scroll back through.
pub const USUAL_BUDGET: usize = 128 << 20;
/// The most that one view can want at once. No screen shows more.
const MOST_WANTED: usize = 512;
/// Views that are remembered: lists, a preview, a viewer, in every tab on show.
const MOST_VIEWS: usize = 32;
/// Files known to have no thumbnail. More are asked about again when they are next shown.
const MOST_FAILED: usize = 10_000;
/// The sides that thumbnails are made in.
const SIDES: [u32; 7] = [64, 128, 256, 512, 1024, 2048, 4096];

/// The side a thumbnail is made in when `wanted` pixels are to be filled.
pub fn side_for(wanted: f32) -> u32 {
    let [.., largest] = SIDES;
    SIDES
        .into_iter()
        .find(|&side| wanted <= side as f32)
        .unwrap_or(largest)
}

/// A thumbnail that a view wants.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Wanted {
    /// The file, or the folder whose cover it is.
    pub path: Arc<Path>,
    /// When it was last changed. Another time asks for another thumbnail.
    pub modified: Option<SystemTime>,
    /// One of the sides that [`side_for`] gives.
    pub side: u32,
}

/// A thumbnail to be shown. Cloning shares it.
#[derive(Clone, Debug)]
pub struct Thumbnail {
    /// Another number for every one that was made: what a texture can be known by.
    pub id: u64,
    /// The picture.
    pub pixels: Pixels,
    /// How large the original is.
    pub size: [u32; 2],
    /// Its colours.
    pub colours: Arc<Colours>,
    /// When it was ready, for fading it in.
    pub made: Instant,
}

/// Makes thumbnails on threads of its own and keeps the latest. Each view says what it shows,
/// the most important first; the view that changed last goes first, and what no view shows any
/// more is not made.
#[derive(Debug)]
pub struct Thumbnails {
    shared: Arc<Shared>,
    pool: Pool,
    workers: usize,
}

#[derive(Debug)]
struct Shared {
    maker: Arc<Maker>,
    wake: Wake,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    files: HashMap<Arc<Path>, Known>,
    /// The one that changed last is at the end.
    views: Vec<View>,
    waiting: VecDeque<Wanted>,
    running: Vec<Running>,
    /// Workers that have not found the queue empty yet.
    workers: usize,
    /// Bytes of all pixels in `files`.
    bytes: usize,
    budget: usize,
    /// Counts what happens, to tell what was used last.
    clock: u64,
    generation: u64,
}

/// One that is being made.
#[derive(Clone, Debug)]
struct Running {
    number: u64,
    wanted: Wanted,
    cancel: Cancel,
}

#[derive(Debug)]
struct View {
    id: u64,
    wanted: Vec<Wanted>,
}

/// What there is of one file as it was at one time.
#[derive(Debug)]
struct Known {
    modified: Option<SystemTime>,
    made: Vec<Kept>,
    /// Since when it is known that none can be made.
    failed: Option<Instant>,
}

#[derive(Debug)]
struct Kept {
    side: u32,
    /// Whether it is the picture at its full size, which serves every larger side too.
    whole: bool,
    thumbnail: Thumbnail,
    used: u64,
}

impl Kept {
    fn serves(&self, side: u32) -> bool {
        self.side == side || (self.whole && self.side < side)
    }
}

impl Known {
    /// Whether it failed so lately that it is not tried again.
    fn has_failed(&self) -> bool {
        self.failed.is_some_and(|at| at.elapsed() < FAILURE_HOLDS)
    }

    fn settles(&self, wanted: &Wanted) -> bool {
        self.modified == wanted.modified
            && (self.has_failed() || self.made.iter().any(|kept| kept.serves(wanted.side)))
    }
}

impl State {
    fn is_shown(&self, wanted: &Wanted) -> bool {
        self.views.iter().any(|view| view.wanted.contains(wanted))
    }

    /// Lines up what the views want and is not there yet, and cancels what none wants.
    fn plan(&mut self) {
        for running in &self.running {
            if !self.is_shown(&running.wanted) {
                running.cancel.cancel();
            }
        }
        let mut seen: HashSet<&Wanted> = self.running.iter().map(|run| &run.wanted).collect();
        let mut waiting = VecDeque::new();
        for wanted in self.views.iter().rev().flat_map(|view| &view.wanted) {
            let known = self.files.get(&wanted.path);
            if !known.is_some_and(|known| known.settles(wanted)) && seen.insert(wanted) {
                waiting.push_back(wanted.clone());
            }
        }
        self.waiting = waiting;
    }

    /// Makes room once there is more than the budget: what was not used for the longest time
    /// goes, but nothing that is on show. It goes some way below, so as not to be back at once.
    fn make_room(&mut self) {
        if self.bytes <= self.budget {
            return;
        }
        let mut shown: HashMap<&Path, Vec<u32>> = HashMap::new();
        for wanted in self.views.iter().flat_map(|view| &view.wanted) {
            shown.entry(&wanted.path).or_default().push(wanted.side);
        }
        let mut idle = vec![];
        for (path, known) in &self.files {
            let sides = shown.get(&**path).map_or(&[][..], Vec::as_slice);
            for kept in &known.made {
                if !sides.iter().any(|&side| kept.serves(side)) {
                    idle.push((kept.used, kept.thumbnail.pixels.bytes()));
                }
            }
        }
        idle.sort_unstable();
        let mut going = HashSet::new();
        for (used, bytes) in idle {
            if self.bytes <= self.budget / 8 * 7 {
                break;
            }
            self.bytes -= bytes;
            going.insert(used);
        }
        for known in self.files.values_mut() {
            known.made.retain(|kept| !going.contains(&kept.used));
        }
        self.files
            .retain(|_, known| known.failed.is_some() || !known.made.is_empty());
    }

    /// Forgets which files failed, once they are too many, but for those on show.
    fn forget_failures(&mut self) {
        if self
            .files
            .values()
            .filter(|known| known.failed.is_some())
            .count()
            <= MOST_FAILED
        {
            return;
        }
        let shown = self.views.iter().flat_map(|view| &view.wanted);
        let shown: HashSet<&Path> = shown.map(|wanted| &*wanted.path).collect();
        self.files
            .retain(|path, known| known.failed.is_none() || shown.contains(&**path));
    }

    /// While what is on show takes twice the budget by itself, no more is made: the rest keeps
    /// its icon.
    fn is_full(&self) -> bool {
        self.bytes > self.budget.saturating_mul(2)
    }

    /// The next one to make.
    fn next(&mut self) -> Option<Running> {
        if self.is_full() {
            return None;
        }
        self.clock += 1;
        let running = Running {
            number: self.clock,
            wanted: self.waiting.pop_front()?,
            cancel: Cancel::new(),
        };
        self.running.push(running.clone());
        Some(running)
    }

    /// The entry of a file as it is at `modified`. What was known of another time goes.
    fn known(&mut self, path: &Arc<Path>, modified: Option<SystemTime>) -> &mut Known {
        let known = self
            .files
            .entry(Arc::clone(path))
            .or_insert_with(|| Known::of(modified));
        if known.modified != modified {
            self.bytes -= known.bytes();
            *known = Known::of(modified);
        }
        known
    }

    fn done(&mut self, run: &Running, made: Option<(Thumbnail, bool)>) {
        let wanted = &run.wanted;
        let index = self.running.iter().position(|one| one.number == run.number);
        let shown = self.is_shown(wanted);
        let known = self.files.get(&wanted.path);
        let of_another_time = known.is_some_and(|known| known.modified != wanted.modified);
        // The file was forgotten or has changed meanwhile, and this is not of what it is now.
        let Some(index) = index else {
            return;
        };
        self.running.swap_remove(index);
        if of_another_time && !shown {
            return;
        }
        self.generation += 1;
        self.clock += 1;
        let used = self.clock;
        match made {
            Some((thumbnail, whole)) => {
                let bytes = thumbnail.pixels.bytes();
                let known = self.known(&wanted.path, wanted.modified);
                known.failed = None;
                known.made.push(Kept {
                    side: wanted.side,
                    whole,
                    thumbnail,
                    used,
                });
                self.bytes += bytes;
                self.make_room();
            }
            // It may be wanted again by now. Then it goes to the front, where it was.
            None if run.cancel.is_cancelled() => {
                if shown {
                    self.waiting.push_front(wanted.clone());
                }
            }
            None => {
                self.known(&wanted.path, wanted.modified).failed = Some(Instant::now());
                self.forget_failures();
            }
        }
    }
}

impl Known {
    fn of(modified: Option<SystemTime>) -> Self {
        Self {
            modified,
            made: vec![],
            failed: None,
        }
    }

    fn bytes(&self) -> usize {
        self.made
            .iter()
            .map(|kept| kept.thumbnail.pixels.bytes())
            .sum()
    }
}

impl Thumbnails {
    /// `budget` is what the thumbnails that are kept may take, in bytes of pixels.
    pub fn new(maker: Arc<Maker>, wake: Wake, budget: usize) -> Self {
        let state = State {
            files: HashMap::new(),
            views: vec![],
            waiting: VecDeque::new(),
            running: vec![],
            workers: 0,
            bytes: 0,
            budget,
            clock: 0,
            generation: 0,
        };
        let shared = Arc::new(Shared {
            maker,
            wake,
            state: Mutex::new(state),
        });
        let workers = threads(MOST_WORKERS);
        let pool = Pool::new("thumbnails", workers);
        // Which files the desktop's thumbnailers are for is read once, away from the frame.
        let reading = Arc::clone(&shared);
        pool.run(move || {
            reading.maker.thumbnailers();
            lock(&reading.state).generation += 1;
            reading.wake.wake();
        });
        Self {
            shared,
            pool,
            workers,
        }
    }

    /// What a view shows now, the most important first. Say it as often as you like: nothing
    /// happens while it stays the same. What no view shows any more is dropped or stopped; what
    /// is ready stays for a while. An empty list ends the view.
    pub fn show(&self, view: u64, mut wanted: Vec<Wanted>) {
        wanted.truncate(MOST_WANTED);
        let mut state = lock(&self.shared.state);
        let index = state.views.iter().position(|known| known.id == view);
        let before = index.and_then(|index| state.views.get(index));
        if before.map_or(&[][..], |view| &view.wanted) == wanted {
            return;
        }
        if let Some(index) = index {
            state.views.remove(index);
        }
        if !wanted.is_empty() {
            state.views.push(View { id: view, wanted });
        }
        if state.views.len() > MOST_VIEWS {
            state.views.remove(0);
        }
        self.plan(&mut state);
    }

    fn plan(&self, state: &mut State) {
        state.plan();
        state.make_room();
        while state.workers < self.workers.min(state.waiting.len()) {
            state.workers += 1;
            let shared = Arc::clone(&self.shared);
            self.pool.run(move || shared.work());
        }
    }

    /// The thumbnail of a file as it was at `modified`, in the size of `side`, or in another one
    /// while that is being made. It only looks: what is to be made is said with [`Self::show`].
    pub fn get(&self, path: &Path, modified: Option<SystemTime>, side: u32) -> Option<Thumbnail> {
        let mut state = lock(&self.shared.state);
        state.clock += 1;
        let clock = state.clock;
        let known = state.files.get_mut(path)?;
        if known.modified != modified {
            return None;
        }
        let kept = known
            .made
            .iter_mut()
            .min_by_key(|kept| (!kept.serves(side), kept.side.abs_diff(side)))?;
        kept.used = clock;
        Some(kept.thumbnail.clone())
    }

    /// How large the original of a thumbnail is, when one is there in any size.
    pub fn size(&self, path: &Path) -> Option<[u32; 2]> {
        let state = lock(&self.shared.state);
        let kept = state.files.get(path)?.made.first()?;
        Some(kept.thumbnail.size)
    }

    /// Tries again to make what could not be made: when the person asks for all to be read anew.
    pub fn try_again(&self) {
        self.shared.maker.try_again();
        let mut state = lock(&self.shared.state);
        for known in state.files.values_mut() {
            known.failed = None;
        }
        state.files.retain(|_, known| !known.made.is_empty());
        self.plan(&mut state);
    }

    /// Whether no thumbnail could be made of the file as it was at `modified` when it was last
    /// tried.
    pub fn failed(&self, path: &Path, modified: Option<SystemTime>) -> bool {
        let state = lock(&self.shared.state);
        let known = state.files.get(path);
        known.is_some_and(|known| known.failed.is_some() && known.modified == modified)
    }

    /// Whether a file of this name can have a thumbnail.
    pub fn can(&self, name: &str) -> bool {
        self.shared.maker.can(name)
    }

    /// Whether the first page of a text of this name can be shown; see [`Maker::has_page`].
    pub fn has_page(&self, name: &str) -> bool {
        self.shared.maker.has_page(name)
    }

    /// Forgets what is known of a file. What a view shows of it is made again.
    pub fn forget(&self, path: &Path) {
        let mut state = lock(&self.shared.state);
        if let Some(known) = state.files.remove(path) {
            state.bytes -= known.bytes();
        }
        state.running.retain(|running| {
            let other = *running.wanted.path != *path;
            if !other {
                running.cancel.cancel();
            }
            other
        });
        self.plan(&mut state);
    }

    /// Keeps `bytes` of pixels from now on.
    pub fn set_budget(&self, bytes: usize) {
        let mut state = lock(&self.shared.state);
        if state.budget != bytes {
            state.budget = bytes;
            self.plan(&mut state);
        }
    }

    /// Another number whenever something was made or given up on.
    pub fn generation(&self) -> u64 {
        lock(&self.shared.state).generation
    }

    /// Bytes of pixels that are kept.
    pub fn bytes(&self) -> usize {
        lock(&self.shared.state).bytes
    }

    /// Whether nothing is being made: everything that is shown is there or has failed, or there
    /// is no more room.
    pub fn is_idle(&self) -> bool {
        let state = lock(&self.shared.state);
        state.running.is_empty() && (state.waiting.is_empty() || state.is_full())
    }
}

#[cfg(test)]
impl Thumbnails {
    /// The names of the files that wait, the next one first.
    pub(super) fn waiting_names(&self) -> Vec<String> {
        let state = lock(&self.shared.state);
        let name = |wanted: &Wanted| {
            wanted
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        };
        state.waiting.iter().filter_map(name).collect()
    }

    /// Has all that failed have done so longer ago than it is believed.
    pub(super) fn let_failures_age(&self) {
        // A computer that has just been started knows no time before that.
        let Some(long_ago) = Instant::now().checked_sub(FAILURE_HOLDS * 2) else {
            return;
        };
        for known in lock(&self.shared.state).files.values_mut() {
            known.failed = known.failed.map(|_| long_ago);
        }
    }
}

impl Drop for Thumbnails {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        state.waiting.clear();
        state.views.clear();
        for running in &state.running {
            running.cancel.cancel();
        }
    }
}

impl Shared {
    /// Makes one after the other until none waits.
    fn work(&self) {
        loop {
            let mut state = lock(&self.state);
            let Some(running) = state.next() else {
                state.workers -= 1;
                return;
            };
            drop(state);
            self.make(&running);
        }
    }

    fn make(&self, running: &Running) {
        let Wanted {
            path,
            modified,
            side,
        } = &running.wanted;
        let made = self.maker.begin(path, *modified, *side, &running.cancel);
        let ready = made.as_ref().map(thumbnail);
        lock(&self.state).done(running, ready);
        self.wake.wake();
        // It is on the screen by now; other programs can wait for theirs.
        if let Some(made) = made {
            self.maker.finish(path, *modified, *side, &made);
        }
    }
}

fn thumbnail(made: &Made) -> (Thumbnail, bool) {
    let thumbnail = Thumbnail {
        id: number(),
        pixels: made.picture.pixels.clone(),
        size: made.picture.size,
        colours: Arc::new(Colours::of(&made.picture.pixels)),
        made: Instant::now(),
    };
    (thumbnail, made.whole)
}
