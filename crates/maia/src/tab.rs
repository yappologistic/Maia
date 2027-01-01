//! A tab: one place, what was read of it, how it is shown, and what is chosen in it.

mod added;
mod again;
mod choice;
mod chosen;
mod coming;
pub mod gathered;
mod made;
mod marks;
mod past;
mod shown;
mod tree;
mod trip;

use std::collections::HashSet;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::people;
use maia_base::the_bin;
use maia_base::work::{Cancel, Pool};
use maia_fs::facts::Facts;
use maia_fs::gather::{Branches, Gather, Piece};
use maia_fs::kind::Kind;
use maia_fs::listing::{Batch, Item, Listing};
use maia_fs::look::{Folders, SaveScope, ViewSettings};
use maia_fs::query::Filter;
use maia_fs::smart::{Skip, SmartFolder};
use maia_fs::tags::Tags;
use maia_fs::view::{Count, Pick, View};
use maia_ops::Trash;
use maia_ops::archive::Lock;
use rune::{Live, TextEdit};

use crate::find::Inside;
use crate::list::{Mode, Spot};
use crate::page::{Page, Stand};
use crate::place;
use crate::views::stack::Ways;
use again::Again;
pub use choice::{Choice, Reach, Step};
use coming::Coming;
use gathered::Trashed;
use made::Awaited;
pub use made::Held;
use marks::InTree;
pub use past::{Moment, Past};
use tree::Deep;
pub use tree::MOST_OPEN;
use trip::Trip;

/// Lists up to this long are worked out at once. That takes less than a millisecond, and nothing
/// of the last place is seen in between.
const AT_ONCE: u32 = 4_000;
/// How long a folder one goes to is waited for before a frame is drawn without it. Most are read
/// within it: they are there in the frame that follows the press, and none is drawn in between
/// that has the files of the last place under the name of this one.
const SOON: Duration = Duration::from_millis(4);
/// While a search below a folder is under way, its list is worked out again this often at most,
/// or as many times slower as working it out takes.
const PACE: Duration = Duration::from_millis(120);
/// A folder in which others change things all the time is read a fifth of the time at most, and
/// what is new in it is never older than this and one reading.
const LONGEST: Duration = Duration::from_secs(1);

/// What a list shows that is the same in every tab: what the person set, and what is known of
/// files besides what the folder says.
#[derive(Clone)]
pub struct Rules {
    /// Names that begin with a dot.
    pub show_hidden: bool,
    /// What programs leave behind.
    pub show_system: bool,
    /// Folders before files, after them or among them.
    pub folders: Folders,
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
    /// The person's trash.
    pub trash: Trash,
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
    /// The trash of every disk together.
    Trash(Receiver<Trashed>),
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
    /// Whether it shows the trash of every disk together, for which there is no folder.
    pub is_gathered: bool,
    /// The folders that its things are in, once those were read.
    bins: Vec<PathBuf>,
    /// They are others than before, and not watched yet.
    has_new_bins: bool,
    /// Its order, groups, columns and size.
    pub settings: ViewSettings,
    /// How far the view reaches, when it is one saved for this folder.
    pub scope: Option<SaveScope>,
    /// The view of folders without a saved one, while a saved one is shown.
    free: Option<ViewSettings>,
    /// The view as it was when it was last asked whether somebody changed it.
    worn: Option<ViewSettings>,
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
    /// Since when it is on the way to a place, with the list of the last one still in sight.
    way: Option<Instant>,
    /// From where the list came that is there.
    pub trip: Trip,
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
    /// It was chosen just now, and the view that is to have it is not there yet.
    has_made: bool,
    again: Again,
    /// Whether the folder has changed since it was last read, or while it was.
    late: bool,
    /// Until when it is not read again for what others change in it.
    rests: Option<Instant>,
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
            is_gathered: false,
            bins: Vec::new(),
            has_new_bins: false,
            settings,
            scope: None,
            free: None,
            worn: None,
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
            way: None,
            trip: Trip::default(),
            stale: false,
            sifts: false,
            built: Instant::now(),
            took: Duration::ZERO,
            restore: None,
            page: None,
            stand: Stand::default(),
            awaited: None,
            has_made: false,
            again: Again::default(),
            late: false,
            rests: None,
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

    /// Whether the folder has changed and is read again soon.
    #[cfg(any(test, feature = "pictures"))]
    pub fn is_behind(&self) -> bool {
        self.late
    }

    /// Whether more is still being read or worked out.
    pub fn is_busy(&self) -> bool {
        !matches!(self.reading, Reading::Done)
            || self.branches.waiting() > 0
            || self.deep.is_going()
            || self.coming.is_some()
            || self.building.is_some() && self.view.all == Count::default()
            || self.inside.as_ref().is_some_and(Inside::is_busy)
    }

    /// Counts the times a folder of it was read.
    pub fn reads(&self) -> u64 {
        self.reads
    }

    /// Whether its items are on the disk, so that something can be done to them there. Those of a
    /// gathered trash have to be put back first: they are not called there as they are shown.
    pub fn is_real(&self) -> bool {
        self.archive.is_none() && !self.is_gathered && !place::is_drawn(&self.path)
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
        if let Some(restore) = &self.restore
            && (!self.is_here() || self.listing.is_empty())
        {
            // Nothing of it was seen yet, so it is still to be as it was left before.
            return Moment {
                path: self.path.clone(),
                smart: self.smart.clone(),
                flat: self.flat,
                ..restore.clone()
            };
        }
        Moment {
            path: self.path.clone(),
            smart: self.smart.clone(),
            flat: self.flat,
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
        self.settle_at(to, rules, shop);
    }

    fn settle_at(&mut self, to: Moment, rules: &Rules, shop: &Workshop) {
        self.set_out(&to.path);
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
        self.smart.clone_from(&to.smart);
        self.is_gathered = self.smart.is_none() && rules.trash.is_gathered(&self.path);
        self.bins.clear();
        self.flat = to.flat && !self.is_gathered;
        let ranks = self.smart.as_ref().filter(|smart| smart.tag.is_empty());
        self.rank = ranks.map(|smart| {
            Arc::new(maia_fs::query::parse(
                &smart.query_text(),
                maia_base::time::now(),
                &people::numbers,
            ))
        });
        self.filter = TextEdit::default();
        self.wanted = Arc::default();
        (self.contents, self.inside) = (None, None);
        self.limited = None;
        self.carry_status();
        self.restore = Some(to);
        self.read(rules, shop);
    }

    /// Looks for what `smart` finds now, in place of what it found before.
    pub fn look_for(&mut self, smart: SmartFolder, rules: &Rules, shop: &Workshop) {
        let now = self.moment();
        let again = Moment {
            cursor: now.cursor,
            left: now.left,
            chosen: now.chosen,
            scroll: now.scroll,
            ..Moment::found(smart)
        };
        self.settle_at(again, rules, shop);
    }

    /// Reads the place, again when it is listed already: that list stays until the new is there,
    /// and what is chosen by then stays chosen.
    pub fn read(&mut self, rules: &Rules, shop: &Workshop) {
        if self.newest().root() != self.path {
            self.forget_coming();
        }
        self.trouble = None;
        (self.more, self.walked) = (false, None);
        // Until it is read again it is still in the one that it was in.
        self.archive.take_if(|it| !self.path.starts_with(it));
        self.again = self.again.anew();
        (self.late, self.rests) = (false, None);
        self.branches = Branches::new(shop.wake.clone());
        if place::is_drawn(&self.path) {
            if place::is_computer(&self.path) {
                self.reading = Reading::Drives;
            } else {
                self.reading = Reading::Done;
                self.show(Listing::new(&self.path));
            }
            return;
        }
        if self.is_gathered {
            return self.read_trash(rules, shop);
        }
        if self.flat {
            self.reading = Reading::Gather(self.walk(rules, shop));
            // Found a few at a time, so the first of them have to have somewhere to go.
            self.show(Listing::new(&self.path));
            return;
        }
        self.reading = Reading::Gather(Gather::folder(self.path.clone(), shop.wake.clone()));
        if self.is_tree() {
            self.read_open();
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
        self.open_again();
        self.take_branches();
        let mut changed = self.poll_inside(rules, shop) | self.leave_behind();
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
            Reading::Trash(answer) => match answer.try_recv() {
                Ok(Ok((bins, batch))) => {
                    self.has_new_bins |= self.bins != bins;
                    self.bins = bins;
                    self.put(batch);
                }
                Ok(Err(error)) => self.fail(Trouble::Said(maia_base::say::error(&error))),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.fail(Trouble::Said(
                        concat!(the_bin!(), " could not be read.").into(),
                    ));
                }
            },
            Reading::Gather(_) => self.take_gathered(shop),
        }
    }

    fn take_gathered(&mut self, shop: &Workshop) {
        let patience = self
            .way
            .map_or(Duration::ZERO, |since| SOON.saturating_sub(since.elapsed()));
        let Reading::Gather(gather) = &mut self.reading else {
            return;
        };
        let (mut whole, mut failed) = (None, None);
        while let Some(piece) = gather.take_within(patience) {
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
            self.rests = Some(Instant::now() + (gather.age() * 4).min(LONGEST));
            self.reading = Reading::Done;
            self.stale = true;
        }
        match (failed.as_ref().map(io::Error::kind), failed, whole) {
            (Some(ErrorKind::NotFound | ErrorKind::NotADirectory), ..) => self.read_archive(shop),
            (_, Some(error), _) => self.fail(Trouble::Said(maia_base::say::unread(&error))),
            // It says itself that all is read.
            (_, None, Some(batch)) => self.put_folder(batch),
            (_, None, None) if done => self.walked(),
            _ => {}
        }
    }

    fn fail(&mut self, trouble: Trouble) {
        (self.reading, self.archive) = (Reading::Done, None);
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

    /// Whether what is listed is of this place. On the way to a new one the list of the last stays
    /// in sight, which can be long on a slow disk. Nothing in there is chosen any more, and only
    /// the mouse chooses anew: a key is meant for the files one goes to.
    pub fn is_here(&self) -> bool {
        self.way.is_none()
    }

    /// Whether what is listed are the drives, also on the way elsewhere.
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
}

#[cfg(test)]
mod tests;
