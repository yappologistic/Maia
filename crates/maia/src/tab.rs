//! A tab: one place, what was read of it, how it is shown, and what is chosen in it.

mod again;
mod choice;
mod coming;
mod made;
mod marks;
mod past;
mod shown;
mod tree;

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::people;
use maia_base::work::{Cancel, Pool};
use maia_fs::facts::Facts;
use maia_fs::gather::{Branches, Gather, Piece};
use maia_fs::kind::Kind;
use maia_fs::listing::{Batch, Item, Listing};
use maia_fs::look::{SaveScope, ViewSettings};
use maia_fs::query::Filter;
use maia_fs::smart::{Skip, SmartFolder};
use maia_fs::tags::Tags;
use maia_fs::view::{Pick, View};
use maia_ops::archive::Lock;
use rune::{Live, TextEdit};

pub use choice::{Choice, Reach, Step};
pub use past::{Moment, Past};

use crate::find::Inside;
use again::Again;
use coming::Coming;
use made::Awaited;
use marks::InTree;
use tree::Deep;
pub use tree::MOST_OPEN;

use crate::list::{Mode, Spot};
use crate::page::{Page, Stand};
use crate::place;
use crate::views::stack::Ways;

/// Lists up to this long are worked out at once. That takes less than a millisecond, and nothing
/// of the last place is seen in between.
const AT_ONCE: u32 = 4_000;
/// While a search below a folder is under way, its list is worked out again this often at most,
/// or as many times slower as working it out takes.
const PACE: Duration = Duration::from_millis(120);

/// What a list shows that is the same in every tab: what the person set, and what is known of
/// files besides what the folder says.
#[derive(Clone)]
pub struct Rules {
    /// Names that begin with a dot.
    pub show_hidden: bool,
    /// What programs leave behind.
    pub show_system: bool,
    /// Folders before files.
    pub folders_first: bool,
    /// Whether a search below a folder goes on into other drives.
    pub other_disks: bool,
    /// Kept before everything else.
    pub pinned: Arc<HashSet<PathBuf>>,
    /// Put next.
    pub recent: Arc<HashSet<PathBuf>>,
    /// What an app that asks for a file lets through.
    pub pick: Option<Pick>,
    /// Who knows the rest.
    pub facts: Arc<dyn Facts>,
    /// The tags on files.
    pub tags: Arc<Tags>,
    /// Folders that smart folders do not look into, such as what a build leaves behind.
    pub skip: Skip,
}

/// Where a tab's work is done, and who hears that it is.
#[derive(Clone)]
pub struct Workshop {
    /// Threads for lists that take a moment.
    pub pool: Arc<Pool>,
    /// Woken when something is new.
    pub wake: Wake,
}

/// What an archive holds in one of its folders, and where the archive is.
pub type InArchive = Result<(PathBuf, Batch), Trouble>;
/// Reads a path that is no folder on the disk but one in an archive; `None` when it is neither.
pub type ReadArchive = Arc<dyn Fn(&Path) -> Option<InArchive> + Send + Sync>;

/// How what is shown is being read.
#[derive(Default)]
enum Reading {
    /// All of it is there.
    #[default]
    Done,
    /// A folder, or everything below one.
    Gather(Gather),
    /// The drives, which come from elsewhere: see [`Tab::put`].
    Drives,
    /// What an archive holds, or the nearest folder that is there when it is in none.
    Archive(Receiver<Result<InArchive, PathBuf>>),
}

/// A list that is being worked out.
struct Building {
    cancel: Cancel,
    answer: Receiver<(View, Duration)>,
}

impl Drop for Building {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Why a place cannot be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// It is not there any more.
    Gone,
    /// It is, and this is what the system said.
    Said(String),
    /// It is in this archive, which takes a password.
    Locked(PathBuf, Lock),
}

/// What a list knows of its place, to show it elsewhere at once.
pub struct Known {
    listing: Listing,
    view: Arc<View>,
    scroll: f32,
}

/// A tab.
pub struct Tab {
    /// Its own number in the window.
    pub id: u64,
    /// The place it shows.
    pub path: PathBuf,
    /// The smart folder, when it shows one.
    pub smart: Option<SmartFolder>,
    /// Whether it stays at the left and is not closed with others.
    pub pinned: bool,
    /// The folder it was put back to and that was not seen yet.
    unseen: Option<PathBuf>,
    /// Whether it shows the files at any depth.
    pub flat: bool,
    /// The archive it looks into.
    pub archive: Option<PathBuf>,
    /// Its order, groups, columns and size.
    pub settings: ViewSettings,
    /// How far the view reaches, when it is one saved for this folder.
    pub scope: Option<SaveScope>,
    /// The view of folders without a saved one, while a saved one is shown.
    free: Option<ViewSettings>,
    /// The way here.
    pub past: Past,
    /// What the smart folder looks for, to put the best match first.
    rank: Option<Arc<Filter>>,
    /// What is typed in the filter.
    pub filter: TextEdit,
    /// What that means.
    wanted: Arc<Filter>,
    /// Files with the filter's words inside, when that is where they are looked for.
    pub contents: Option<Arc<HashSet<PathBuf>>>,
    /// The search that finds them.
    pub inside: Option<Inside>,
    /// Only these, when the list is limited to them.
    pub limited: Option<Arc<HashSet<PathBuf>>>,
    /// Not these.
    pub without: Option<Arc<HashSet<PathBuf>>>,
    /// What git says of what is listed.
    git: Option<InTree>,
    /// Whether only what changed since the last commit is listed.
    pub only_changed: bool,
    /// Folders of the tree that are open.
    pub open: Arc<HashSet<PathBuf>>,
    /// Groups that are folded.
    pub closed: Arc<HashSet<String>>,
    /// What was read.
    pub listing: Listing,
    /// What is listed of it.
    pub view: Arc<View>,
    /// Counts the times `view` was replaced.
    pub version: u64,
    /// What is chosen.
    pub choice: Choice,
    /// How far down it is, in points.
    pub scroll: f32,
    /// How far its columns are moved to the left, where they are wider than the panel.
    pub across: Live<[f32; 2]>,
    /// Where it goes once drawn: to the cursor, or this far down.
    pub glance: Option<Glance>,
    /// Whether there was more below the folder than is listed.
    pub more: bool,
    /// How long reading everything below the folder took.
    pub walked: Option<Duration>,
    /// Why there is nothing.
    pub trouble: Option<Trouble>,
    reading: Reading,
    /// How often something was read.
    reads: u64,
    /// How often it went somewhere, or was about to.
    pub trips: u64,
    /// The cards of the stack on their way to their places.
    pub cards: Ways,
    branches: Branches,
    /// Everything below a folder being opened in the tree.
    pub deep: Deep,
    building: Option<Building>,
    /// What was read and is not listed yet.
    coming: Option<Coming>,
    /// Something `view` depends on has changed.
    stale: bool,
    /// The filter has, and `view` is not of it yet.
    sifts: bool,
    built: Instant,
    took: Duration,
    /// What is chosen again once the place is read.
    restore: Option<Moment>,
    /// What is shown besides the list, or in place of it.
    pub page: Option<Box<dyn Page>>,
    /// Where that stands.
    pub stand: Stand,
    /// What was just made and is chosen when it is there, and since when.
    awaited: Option<Awaited>,
    again: Again,
    read_archive: ReadArchive,
}

/// Where a list goes once it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Glance {
    /// To where the keyboard is, by no more than it takes.
    Cursor,
    /// The same, once the list is in the order that was asked for.
    Ordered,
    /// This far down.
    To(f32),
    /// So that an item stays under the pointer.
    Under(Spot),
}

impl Tab {
    /// A tab that shows nothing yet; see [`Tab::go`].
    pub fn new(id: u64, settings: ViewSettings, wake: &Wake, read_archive: ReadArchive) -> Self {
        Self {
            id,
            path: PathBuf::new(),
            smart: None,
            rank: None,
            pinned: false,
            unseen: None,
            flat: false,
            archive: None,
            settings,
            scope: None,
            free: None,
            past: Past::default(),
            filter: TextEdit::default(),
            wanted: Arc::default(),
            contents: None,
            inside: None,
            limited: None,
            without: None,
            git: None,
            only_changed: false,
            open: Arc::default(),
            closed: Arc::default(),
            listing: Listing::new(Path::new("/")),
            view: Arc::default(),
            version: 0,
            choice: Choice::default(),
            scroll: 0.0,
            across: Live::new([0.0; 2]),
            glance: None,
            more: false,
            walked: None,
            trouble: None,
            reading: Reading::Done,
            reads: 0,
            trips: 0,
            cards: Ways::default(),
            branches: Branches::new(wake.clone()),
            deep: Deep::default(),
            building: None,
            coming: None,
            stale: false,
            sifts: false,
            built: Instant::now(),
            took: Duration::ZERO,
            restore: None,
            page: None,
            stand: Stand::default(),
            awaited: None,
            again: Again::default(),
            read_archive,
        }
    }

    /// What the tab is called.
    pub fn title(&self) -> String {
        if let Some(page) = self.page.as_ref().filter(|_| self.hides_list()) {
            return page.title();
        }
        match &self.smart {
            Some(smart) => smart.name.clone(),
            None => place::name(&self.path),
        }
    }

    /// Whether a page stands in place of the list, which is out of sight.
    pub fn hides_list(&self) -> bool {
        self.page.is_some() && self.stand == Stand::Over
    }

    /// The list comes into sight: its viewport is new and begins at the top.
    pub fn come_back(&mut self) {
        self.glance = Some(Glance::To(self.scroll));
    }

    /// Whether a page stands beside the list.
    pub fn has_page_aside(&self) -> bool {
        self.page.is_some() && self.stand != Stand::Over
    }

    /// Whether keys are for the page, and not for the list.
    pub fn page_has_keys(&self) -> bool {
        self.page.is_some() && self.stand != Stand::Aside
    }

    /// Whether the page is what the place itself shows, not something opened over it.
    pub fn page_is_place(&self) -> bool {
        place::is_github(&self.path)
    }

    /// Whether what is listed is still of the filter before.
    pub fn is_sifting(&self) -> bool {
        self.sifts
    }

    /// Whether more is still being read or worked out.
    pub fn is_busy(&self) -> bool {
        !matches!(self.reading, Reading::Done)
            || self.branches.waiting() > 0
            || self.deep.is_going()
            || self.coming.is_some()
            || self.inside.as_ref().is_some_and(Inside::is_busy)
    }

    /// Counts the times a folder of it was read.
    pub fn reads(&self) -> u64 {
        self.reads
    }

    /// Whether its items are on the disk, so that something can be done to them there.
    pub fn is_real(&self) -> bool {
        self.archive.is_none() && !place::is_drawn(&self.path)
    }

    /// Whether `item` is an archive that can be looked into: not one in another.
    pub fn is_archive(&self, item: &Item<'_>) -> bool {
        self.is_real() && item.kind() == Kind::Archive
    }

    /// The way its items are drawn.
    pub fn mode(&self) -> Mode {
        Mode::of(&self.settings)
    }

    /// Whether folders open in the list itself.
    pub fn is_tree(&self) -> bool {
        self.mode() == Mode::Tree && !self.flat && self.is_real()
    }

    // Going somewhere.

    /// The place as it is now, to come back to.
    pub fn moment(&self) -> Moment {
        Moment {
            path: self.path.clone(),
            cursor: self.cursor_path(),
            left: self.choice.from().and_then(|id| self.path_of(id)),
            chosen: self.paths(self.choice.marks.iter()),
            scroll: self.scroll,
        }
    }

    /// Goes to `to`. `view` is the one saved for it.
    pub fn go(
        &mut self,
        to: Moment,
        view: Option<(ViewSettings, Option<SaveScope>)>,
        rules: &Rules,
        shop: &Workshop,
    ) {
        if !self.path.as_os_str().is_empty() {
            self.past.leave(self.moment());
        }
        self.arrive(to, view, rules, shop);
    }

    /// Goes back or forward to `to`, which [`Past`] gave.
    pub fn arrive(
        &mut self,
        to: Moment,
        view: Option<(ViewSettings, Option<SaveScope>)>,
        rules: &Rules,
        shop: &Workshop,
    ) {
        self.wear(view);
        self.trips += 1;
        self.path.clone_from(&to.path);
        // The keyboard goes with the list, which is what goes there.
        self.stand = match (self.stand, &self.page) {
            (Stand::Aside | Stand::AsideWithKeys, Some(page)) if page.goes_along(&to.path) => {
                Stand::Aside
            }
            _ => {
                self.page = crate::git::page_of_place(&self.path);
                Stand::Over
            }
        };
        self.smart = None;
        self.flat = false;
        self.filter = TextEdit::default();
        self.wanted = Arc::default();
        (self.contents, self.inside) = (None, None);
        self.limited = None;
        self.carry_status();
        self.choice.start_at_first(to.cursor.is_none());
        self.restore = Some(to);
        self.read(rules, shop);
    }

    /// Shows what `smart` finds.
    pub fn go_smart(
        &mut self,
        smart: SmartFolder,
        view: Option<(ViewSettings, Option<SaveScope>)>,
        rules: &Rules,
        shop: &Workshop,
    ) {
        if !self.path.as_os_str().is_empty() {
            self.past.leave(self.moment());
        }
        self.wear(view);
        self.look_for(smart, rules, shop);
    }

    /// Shows what `smart` finds in place of what the tab shows, without a step to go back.
    pub fn look_for(&mut self, smart: SmartFolder, rules: &Rules, shop: &Workshop) {
        self.trips += 1;
        self.path.clone_from(&smart.root);
        let now = maia_base::time::now();
        self.rank = smart.tag.is_empty().then(|| {
            Arc::new(maia_fs::query::parse(
                &smart.query_text(),
                now,
                &people::numbers,
            ))
        });
        self.smart = Some(smart);
        self.flat = true;
        self.filter = TextEdit::default();
        self.wanted = Arc::default();
        (self.contents, self.inside) = (None, None);
        self.choice.start_at_first(true);
        self.restore = Some(Moment::new(self.path.clone()));
        self.read(rules, shop);
    }

    /// Reads the place, again when it is listed already: that list stays until the new is there,
    /// and what is chosen by then stays chosen.
    pub fn read(&mut self, rules: &Rules, shop: &Workshop) {
        if self.newest().root() != self.path {
            self.forget_coming();
        }
        self.trouble = None;
        (self.more, self.walked) = (false, None);
        self.archive = None;
        self.again = Again::default();
        self.branches = Branches::new(shop.wake.clone());
        if place::is_drawn(&self.path) {
            self.reading = if place::is_computer(&self.path) {
                Reading::Drives
            } else {
                Reading::Done
            };
            return;
        }
        if self.flat {
            self.reading = Reading::Gather(self.walk(rules, shop));
            // Found a few at a time, so the first of them have to have somewhere to go.
            self.show(Listing::new(&self.path));
            return;
        }
        self.reading = Reading::Gather(Gather::folder(self.path.clone(), shop.wake.clone()));
        if self.is_tree() {
            for below in self
                .open
                .iter()
                .filter_map(|open| open.strip_prefix(&self.path).ok())
            {
                self.branches.read(&self.path, below.to_owned());
            }
        }
    }

    /// No such folder: it may be one inside an archive.
    fn read_archive(&mut self, shop: &Workshop) {
        let (send, answer) = channel();
        let (path, read, wake) = (
            self.path.clone(),
            Arc::clone(&self.read_archive),
            shop.wake.clone(),
        );
        shop.pool.run(move || {
            if send
                .send(read(&path).ok_or_else(|| again::nearest(&path)))
                .is_ok()
            {
                wake.wake();
            }
        });
        self.reading = Reading::Archive(answer);
    }

    /// Whether it waits for the drives.
    pub fn wants_drives(&self) -> bool {
        matches!(self.reading, Reading::Drives)
    }

    /// Shows items that were not read from the disk, such as the drives.
    pub fn put(&mut self, batch: Batch) {
        self.unseen = None;
        self.reading = Reading::Done;
        let mut listing = Listing::new(&self.path);
        if self.is_tree() && self.newest().root() == self.path {
            listing = self.newest().clone();
        }
        // The folders that are open in the list are on their way too.
        listing.begin_again(batch, |below| self.open.contains(&self.path.join(below)));
        self.show(listing);
    }

    /// Lists what `known` of the same place says, until it is read.
    pub fn seed(&mut self, known: Known, rules: &Rules, shop: &Workshop) {
        self.scroll = known.scroll;
        // It is there at once; its order is that of the other list until this one has its own.
        self.view = known.view;
        self.version += 1;
        (self.coming, self.building, self.stale) = (None, None, true);
        let restore = self.restore.take().unwrap_or_else(|| self.moment());
        self.replace(known.listing, restore);
        self.glance = None;
        self.poll(rules, shop);
    }

    /// What it lists, for another list of the same place.
    pub fn known(&self) -> Known {
        Known {
            listing: self.listing.clone(),
            view: Arc::clone(&self.view),
            scroll: self.scroll,
        }
    }

    /// Whether what is listed is what was read, put in order.
    pub fn is_ordered(&self) -> bool {
        !self.stale && self.building.is_none()
    }

    fn choose_again(&mut self, moment: &Moment) {
        let chosen = self
            .listing
            .find(moment.chosen.iter().map(PathBuf::as_path));
        let cursor = self.listing.find(moment.cursor.as_deref()).first().copied();
        self.choice.put_back(chosen, cursor);
        let left = self.listing.find(moment.left.as_deref()).first().copied();
        self.choice.go_on_from(left);
    }

    // What arrives from the disk.

    /// Takes in what was read and worked out. True when something on screen has changed.
    pub fn poll(&mut self, rules: &Rules, shop: &Workshop) -> bool {
        self.take_read(shop);
        self.take_again(rules, shop);
        self.take_branches();
        let mut changed = self.poll_inside(rules, shop);
        if let Some(building) = &self.building
            && let Ok((view, took)) = building.answer.try_recv()
        {
            self.building = None;
            self.took = took;
            self.land(view);
            changed = true;
        }
        if self.stale && self.building.is_none() && self.is_due() {
            changed |= self.build(rules, shop);
        }
        changed
    }

    fn take_read(&mut self, shop: &Workshop) {
        match &mut self.reading {
            Reading::Done | Reading::Drives => {}
            Reading::Archive(answer) => match answer.try_recv() {
                Ok(Ok(Ok((archive, batch)))) => {
                    self.reading = Reading::Done;
                    self.archive = Some(archive);
                    self.put(batch);
                }
                Ok(Ok(Err(trouble))) => self.fail(trouble),
                Ok(Err(nearest)) => {
                    self.again.nearest = Some(nearest);
                    self.fail(Trouble::Gone);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.fail(Trouble::Said("The archive could not be read.".into()));
                }
            },
            Reading::Gather(gather) => {
                let mut failed = None;
                let mut whole = None;
                while let Some(piece) = gather.take() {
                    match piece {
                        Piece::Folder(_, Ok(batch)) => whole = Some(batch),
                        Piece::Folder(_, Err(error)) => failed = Some(error),
                        Piece::Part(batch) => {
                            if let Some(fresh) = &mut self.again.fresh {
                                fresh.push(batch);
                            } else {
                                self.listing.push(batch);
                                self.stale = true;
                            }
                        }
                        Piece::End { more } => {
                            self.more = more;
                            self.walked = self.flat.then(|| gather.age());
                        }
                    }
                }
                let done = gather.is_done();
                if done {
                    self.reading = Reading::Done;
                    self.stale = true;
                }
                if let Some(error) = failed {
                    if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) {
                        self.read_archive(shop);
                    } else {
                        self.fail(Trouble::Said(maia_base::say::error(&error)));
                    }
                } else if let Some(batch) = whole {
                    self.reading = Reading::Done;
                    self.put(batch);
                } else if done {
                    self.walked();
                }
            }
        }
    }

    fn fail(&mut self, trouble: Trouble) {
        self.reading = Reading::Done;
        self.trouble = Some(trouble);
        self.show(Listing::new(&self.path));
    }

    // What is listed.

    /// Works the list out anew with the next poll.
    pub fn refresh(&mut self) {
        self.stale = true;
        self.building = None;
    }

    // Items.

    /// The item with this number.
    pub fn item(&self, id: u32) -> Option<Item<'_>> {
        self.listing.item(id)
    }

    /// Whether what is listed are the drives. The list of the place before stays until that of the
    /// new one is there, so [`path`](Self::path) does not tell.
    pub fn shows_drives(&self) -> bool {
        place::is_computer(self.listing.root())
    }

    /// Where the item with this number is.
    pub fn path_of(&self, id: u32) -> Option<PathBuf> {
        self.listing.path(id)
    }

    /// Where these items are.
    pub fn paths(&self, ids: impl IntoIterator<Item = u32>) -> Vec<PathBuf> {
        ids.into_iter()
            .filter_map(|id| self.listing.path(id))
            .collect()
    }

    /// Where the item is that the keyboard is at.
    pub fn cursor_path(&self) -> Option<PathBuf> {
        self.choice.cursor.and_then(|id| self.path_of(id))
    }

    /// Whether keys and commands are for what is chosen: a page may hide it, or have the
    /// keyboard beside it.
    pub fn shows_choice(&self) -> bool {
        !self.page_has_keys() || self.page.as_ref().is_some_and(|page| page.shows_choice())
    }

    /// The items something is done to: the ones chosen, or the one the keyboard is at. None while
    /// a page hides them, for nothing may be done to a file that nobody sees.
    pub fn targets(&self) -> Vec<PathBuf> {
        if !self.shows_choice() {
            return Vec::new();
        }
        self.paths(self.choice.targets(&self.view))
    }

    /// The item that stands in front in a view which has one there, chosen or not.
    pub fn in_front(&self) -> Option<u32> {
        let from = || self.choice.from().filter(|id| self.view.has(*id));
        (self.mode() == Mode::Stack)
            .then(|| from().or_else(|| self.view.items.first().copied()))
            .flatten()
    }

    /// The item that is meant while nothing is chosen, by what opens it.
    pub fn first(&self) -> Option<u32> {
        let is_free = self.choice.cursor.is_none() && self.choice.marks.is_empty();
        let front = self.in_front().filter(|_| is_free);
        front.or_else(|| self.choice.first(&self.view))
    }

    /// Where the keyboard is, with the item that is meant while it is nowhere.
    pub fn at(&self) -> Option<u32> {
        self.choice.cursor.or_else(|| self.first())
    }

    /// Moves the keyboard and shows where it came to.
    pub fn step(&mut self, step: Step, reach: Reach) {
        if let Some(front) = self.in_front() {
            self.choice.go_on_from(Some(front));
        }
        if self.choice.go(&self.view, step, reach) {
            self.glance = Some(Glance::Cursor);
        }
    }

    /// Chooses the item at `path` alone and shows it, now or once it is read.
    pub fn choose_path(&mut self, path: &Path) {
        let found = self
            .listing
            .find([path])
            .first()
            .copied()
            .filter(|id| self.view.has(*id));
        if let Some(id) = found {
            self.choice.only(id);
            self.glance = Some(Glance::Cursor);
        } else {
            self.restore = Some(Moment::at(self.path.clone(), path.to_owned()));
        }
    }
}

#[cfg(test)]
mod tests;
