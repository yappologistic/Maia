//! What is on screen of a listing: which items, in what order, under which groups.
//!
//! [`build`] works it out from an [`Ask`] and touches nothing else, so it can run on a worker
//! while the list on screen is still the last one.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::work::{Cancel, split};

use crate::facts::{ByType, Facts, Nothing, full_type};
use crate::fuzzy::Scratch;
use crate::group::Grouping;
use crate::listing::{Folders, Item, Listing};
use crate::look::{self, GroupBy, ViewSettings};
use crate::marks::Marks;
use crate::order::Order;
use crate::query::{Filter, Search, With};

/// What a list shows of its listing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// The folder's own items.
    #[default]
    Folder,
    /// Folder's items and, inside each folder of the set, that one's.
    Tree(Arc<HashSet<PathBuf>>),
    /// The files at any depth in one run, without the folders on the way.
    Flat,
    /// The same in groups.
    Timeline,
    /// What a search found, folders included.
    Found,
}

/// Says whether an item may be shown.
pub type Pick = Arc<dyn Fn(&Item<'_>) -> bool + Send + Sync>;

/// Everything a view depends on.
#[derive(Clone)]
pub struct Ask {
    /// What was read.
    pub listing: Listing,
    /// Whether it is still being read. A big list is not sorted before it is all there.
    pub partial: bool,
    /// Which part of it.
    pub shape: Shape,
    /// The order, the groups, the types.
    pub settings: ViewSettings,
    /// What is typed in the filter.
    pub filter: Arc<Filter>,
    /// What a smart folder looks for. It ranks its files as long as the filter has no words.
    pub rank: Option<Arc<Filter>>,
    /// Names that begin with a dot.
    pub show_hidden: bool,
    /// What programs leave behind.
    pub show_system: bool,
    /// Folders before files, after them or among them.
    pub folders: look::Folders,
    /// Kept before everything else.
    pub pinned: Arc<HashSet<PathBuf>>,
    /// Put next; empty when recent files have no place of their own.
    pub recent: Arc<HashSet<PathBuf>>,
    /// Only these, when the list is limited to what changed.
    pub only: Option<Arc<HashSet<PathBuf>>>,
    /// Not these nor what is below them.
    pub without: Option<Arc<HashSet<PathBuf>>>,
    /// Files with the filter's words inside, when that is where they are looked for.
    pub contents: Option<Arc<HashSet<PathBuf>>>,
    /// What an app that asks for a file lets through.
    pub pick: Option<Pick>,
    /// Labels of the groups that are folded.
    pub closed: Arc<HashSet<String>>,
    /// Who knows the rest.
    pub facts: Arc<dyn Facts>,
    /// Seconds since 1970.
    pub now: i64,
}

impl fmt::Debug for Ask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ask")
            .field("root", &self.listing.root())
            .finish_non_exhaustive()
    }
}

impl Ask {
    /// Everything of `listing`, by name.
    pub fn new(listing: Listing) -> Self {
        Self {
            listing,
            partial: false,
            shape: Shape::Folder,
            settings: ViewSettings::default(),
            filter: Arc::default(),
            rank: None,
            show_hidden: false,
            show_system: false,
            folders: look::Folders::First,
            pinned: Arc::default(),
            recent: Arc::default(),
            only: None,
            without: None,
            contents: None,
            pick: None,
            closed: Arc::default(),
            facts: Arc::new(Nothing),
            now: maia_base::time::now(),
        }
    }
}

/// How many of each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    /// Folders.
    pub folders: usize,
    /// Files.
    pub files: usize,
    /// What the files are long.
    pub bytes: u64,
}

impl Count {
    fn add(&mut self, item: &Item<'_>) {
        if item.is_folder() {
            self.folders += 1;
        } else {
            self.files += 1;
            self.bytes += item.size();
        }
    }

    fn join(&mut self, other: Self) {
        self.folders += other.folders;
        self.files += other.files;
        self.bytes += other.bytes;
    }
}

/// One line of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// The heading of the group with this number.
    Group(usize),
    /// The item with this number.
    Item(u32),
}

/// A group as it is listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// What it is called.
    pub label: String,
    /// How many items it has, folded or not.
    pub count: usize,
    /// Whether it is folded.
    pub closed: bool,
    /// The row of its heading.
    pub row: usize,
    /// The place of its first item among the items shown.
    pub first: usize,
}

/// A view that was worked out.
#[derive(Clone, Debug, Default)]
pub struct View {
    /// The items in the order they are listed, those of folded groups left out.
    pub items: Vec<u32>,
    /// Each item's place in `items` plus one; 0 for one that is not listed.
    places: Vec<u32>,
    /// The groups in order; none when the list is one run.
    pub groups: Vec<Group>,
    /// Folders that only lead to a match.
    pub dimmed: Marks,
    /// The folder's own items that are listed.
    pub shown: Count,
    /// All its own items.
    pub all: Count,
    /// How many of them are hidden files.
    pub hidden: usize,
}

impl View {
    /// How many lines there are.
    pub fn rows(&self) -> usize {
        self.items.len() + self.groups.len()
    }

    /// What is on line `row`.
    pub fn row(&self, row: usize) -> Option<Row> {
        let after = self.groups.partition_point(|group| group.row <= row);
        if let Some(group) = after.checked_sub(1)
            && self.groups.get(group)?.row == row
        {
            return Some(Row::Group(group));
        }
        self.items.get(row - after).copied().map(Row::Item)
    }

    /// The line of the item at `place`.
    pub fn row_of(&self, place: usize) -> usize {
        // A folded group begins where the next one does, and its heading is above both.
        place + self.groups.partition_point(|group| group.first <= place)
    }

    /// Where the item `id` is among the items listed.
    pub fn place(&self, id: u32) -> Option<usize> {
        self.places
            .get(id as usize)?
            .checked_sub(1)
            .map(|place| place as usize)
    }

    /// Whether the item is listed.
    pub fn has(&self, id: u32) -> bool {
        self.place(id).is_some()
    }
}

/// A list still being read is shown as it comes when it is longer than this, and sorted at the end.
const SORTED_WHILE_READ: u32 = 50_000;
/// Items for which one thread is quick enough.
const FEW: u32 = 16_384;

/// Works out what is listed. `None` when it was cancelled.
pub fn build(ask: &Ask, cancel: &Cancel) -> Option<View> {
    let find = |paths: &Option<Arc<HashSet<PathBuf>>>| {
        let paths = paths.as_ref()?;
        Some(
            ask.listing
                .find(paths.iter().map(PathBuf::as_path))
                .into_iter()
                .collect::<Marks>(),
        )
    };
    let marks = |paths: &HashSet<PathBuf>| {
        ask.listing
            .find(paths.iter().map(PathBuf::as_path))
            .into_iter()
            .collect::<Marks>()
    };
    let work = Work {
        ask,
        cancel,
        search: match &ask.shape {
            _ if ask.contents.is_some() => Search::Nothing,
            Shape::Tree(_) => Search::Name,
            _ => Search::NameAndPath,
        },
        types: ask.settings.only_types.iter().map(String::as_str).collect(),
        only: find(&ask.only),
        contents: find(&ask.contents),
        pinned: marks(&ask.pinned),
        recent: marks(&ask.recent),
    };
    let mut view = View::default();
    let folders = ask.listing.folders();
    let mut inside = HashMap::new();
    let top = if let Shape::Tree(open) = &ask.shape {
        let open = marks(open);
        let mut tree = Tree {
            work: &work,
            folders: &folders,
            open: &open,
            view: &mut view,
            inside: &mut inside,
        };
        tree.branch(folders.items(Path::new(""))?, 0, &mut Judge::default())
    } else {
        // Folders that were unfolded before may still be known.
        let range = if ask.shape == Shape::Folder {
            folders.items(Path::new("")).unwrap_or(0..0)
        } else {
            0..ask.listing.end()
        };
        work.list(range, &mut view)
    };
    if cancel.is_cancelled() {
        return None;
    }
    work.lay_out(top, &inside, &mut view);
    Some(view)
}

/// What came of asking about one item.
enum Verdict {
    /// It is a hidden file.
    Hidden,
    /// Something it is not is asked for.
    Out,
    /// It belongs in the list, and fits this well.
    In(i32),
}

/// What one thread keeps from one item to the next.
#[derive(Default)]
struct Judge<'a> {
    scratch: Scratch,
    types: ByType<bool>,
    /// The last item's folder, and whether everything in it is left out.
    folder: Option<(&'a Path, bool)>,
}

struct Work<'a> {
    ask: &'a Ask,
    cancel: &'a Cancel,
    search: Search,
    types: HashSet<&'a str>,
    only: Option<Marks>,
    contents: Option<Marks>,
    pinned: Marks,
    recent: Marks,
}

impl<'a> Work<'a> {
    fn is_ranked(&self) -> bool {
        self.ask.filter.is_ranked(self.search) || self.ask.rank.is_some()
    }

    fn with(&self) -> With<'a> {
        With {
            root: self.ask.listing.root(),
            facts: &*self.ask.facts,
            search: self.search,
            only_names: false,
        }
    }

    /// Whether the item is among those left out, or below one.
    fn is_left_out(&self, item: &Item<'a>, judge: &mut Judge<'a>) -> bool {
        let Some(without) = &self.ask.without else {
            return false;
        };
        let folder = item.folder();
        let known = judge.folder.filter(|(last, _)| std::ptr::eq(*last, folder));
        let (_, out) = known.unwrap_or_else(|| {
            let mut above = folder
                .ancestors()
                .filter(|above| !above.as_os_str().is_empty());
            let root = self.ask.listing.root();
            let out = above.any(|above| without.contains(&root.join(above)));
            *judge.folder.insert((folder, out))
        });
        out || without.contains(&item.path(self.ask.listing.root()))
    }

    fn is_hidden(&self, item: &Item<'a>, judge: &mut Judge<'a>) -> bool {
        !self.ask.show_hidden && (item.is_hidden() || item.is_inside_hidden())
            || !self.ask.show_system && item.is_system()
            || self.is_left_out(item, judge)
    }

    /// Whether the view lets the item through, whatever is typed in the filter.
    fn is_wanted(&self, id: u32, item: &Item<'a>, judge: &mut Judge<'a>) -> bool {
        let (ask, settings) = (self.ask, &self.ask.settings);
        let flat = matches!(ask.shape, Shape::Flat | Shape::Timeline);
        let kind = if item.is_folder() {
            settings.show_folders && !flat
        } else {
            settings.show_files
        };
        kind && self.only.as_ref().is_none_or(|only| only.has(id))
            && self.contents.as_ref().is_none_or(|found| found.has(id))
            && ask.pick.as_ref().is_none_or(|pick| pick(item))
            && (self.types.is_empty()
                || judge.types.of(item, &*ask.facts, || {
                    self.types.contains(full_type(&*ask.facts, item).as_str())
                }))
    }

    fn judge(&self, id: u32, item: &Item<'a>, judge: &mut Judge<'a>) -> Verdict {
        if self.is_hidden(item, judge) {
            return Verdict::Hidden;
        }
        if !self.is_wanted(id, item, judge) {
            return Verdict::Out;
        }
        let with = self.with();
        let Some(score) = self.ask.filter.score(item, &with, &mut judge.scratch) else {
            return Verdict::Out;
        };
        let own = self.ask.filter.is_ranked(self.search);
        let rank = self.ask.rank.as_ref().filter(|_| !own);
        let ranked = rank.and_then(|rank| rank.score(item, &with, &mut judge.scratch));
        Verdict::In(ranked.unwrap_or(score))
    }

    /// The items of one run that are listed, sorted.
    fn list(&self, range: Range<u32>, view: &mut View) -> Vec<u32> {
        let parts = split(range.len() as u32, FEW, |part| {
            let (mut ids, mut scores, mut all, mut hidden) =
                (Vec::new(), Vec::new(), Count::default(), 0);
            let mut judge = Judge::default();
            self.ask.listing.each(
                range.start + part.start..range.start + part.end,
                |id, item| {
                    if id % 1_024 == 0 && self.cancel.is_cancelled() {
                        return;
                    }
                    all.add(&item);
                    match self.judge(id, &item, &mut judge) {
                        Verdict::Hidden => hidden += 1,
                        Verdict::Out => {}
                        Verdict::In(score) => {
                            ids.push(id);
                            if self.is_ranked() {
                                scores.push(score);
                            }
                        }
                    }
                },
            );
            (ids, scores, all, hidden)
        });
        let (mut ids, mut scores) = (Vec::new(), Vec::new());
        for (part_ids, part_scores, all, hidden) in parts {
            ids.extend(part_ids);
            scores.extend(part_scores);
            view.all.join(all);
            view.hidden += hidden;
        }
        if !(self.ask.partial && self.ask.listing.end() > SORTED_WHILE_READ) {
            self.sort(&mut ids, &scores);
        }
        ids
    }

    fn sort(&self, ids: &mut [u32], scores: &[i32]) {
        if self.cancel.is_cancelled() {
            return;
        }
        let order = Order {
            listing: &self.ask.listing,
            facts: &*self.ask.facts,
            key: self.ask.settings.sort,
            desc: self.ask.settings.desc,
            folders: self.ask.folders,
            pinned: &self.pinned,
            recent: &self.recent,
        };
        order.sort(ids, scores);
    }

    fn group_by(&self) -> GroupBy {
        let settings = &self.ask.settings;
        // A folder read to the bottom can be huge, and columns list each folder in one run.
        let one_run = settings.column_view || settings.stack_view || self.ask.shape == Shape::Flat;
        if one_run {
            GroupBy::None
        } else {
            settings.group
        }
    }

    /// Puts the items in their places, with their groups and what is unfolded below them.
    fn lay_out(&self, top: Vec<u32>, inside: &HashMap<u32, Vec<u32>>, view: &mut View) {
        let by = self.group_by();
        if by == GroupBy::None {
            self.count(&top, view);
            view.items = if inside.is_empty() {
                top
            } else {
                unfold(&top, inside)
            };
        } else {
            let grouping = Grouping {
                listing: &self.ask.listing,
                facts: &*self.ask.facts,
                by,
                desc: self.ask.settings.desc,
                now: self.ask.now,
            };
            for group in grouping.groups(&top) {
                let closed = self.ask.closed.contains(&group.label);
                view.groups.push(Group {
                    label: group.label,
                    count: group.items.len(),
                    closed,
                    row: view.items.len() + view.groups.len(),
                    first: view.items.len(),
                });
                if !closed {
                    self.count(&group.items, view);
                    view.items.extend(unfold(&group.items, inside));
                }
            }
        }
        view.places = vec![0; self.ask.listing.end() as usize];
        for (place, &id) in (1..).zip(&view.items) {
            if let Some(slot) = view.places.get_mut(id as usize) {
                *slot = place;
            }
        }
    }

    fn count(&self, ids: &[u32], view: &mut View) {
        for item in ids.iter().filter_map(|&id| self.ask.listing.item(id)) {
            view.shown.add(&item);
        }
    }
}

/// `top` with what is inside each unfolded folder below it.
fn unfold(top: &[u32], inside: &HashMap<u32, Vec<u32>>) -> Vec<u32> {
    let mut all = Vec::with_capacity(top.len());
    let mut open = vec![top.iter()];
    while let Some(folder) = open.last_mut() {
        let Some(&id) = folder.next() else {
            open.pop();
            continue;
        };
        all.push(id);
        open.extend(inside.get(&id).map(|items| items.iter()));
    }
    all
}

/// Folders unfolded inside each other are followed this far down.
const DEEPEST: usize = 256;

/// A list with the items of unfolded folders below them. While something is searched for, a folder
/// that leads to a match stays, dimmed, so that one sees where each match is.
struct Tree<'a, 'v> {
    work: &'v Work<'a>,
    folders: &'v Folders<'a>,
    open: &'v Marks,
    view: &'v mut View,
    /// What is listed inside each folder.
    inside: &'v mut HashMap<u32, Vec<u32>>,
}

impl<'a> Tree<'a, '_> {
    /// The items of one folder that are listed, sorted; those further in are put in `inside`.
    fn branch(&mut self, range: Range<u32>, depth: usize, judge: &mut Judge<'a>) -> Vec<u32> {
        let mut ids = Vec::new();
        let listing: &'a Listing = &self.work.ask.listing;
        for id in range {
            if self.work.cancel.is_cancelled() {
                return ids;
            }
            let Some(item) = listing.item(id) else {
                continue;
            };
            if depth == 0 {
                self.view.all.add(&item);
            }
            let fits = match self.work.judge(id, &item, judge) {
                Verdict::Hidden => {
                    self.view.hidden += usize::from(depth == 0);
                    continue;
                }
                Verdict::Out => false,
                Verdict::In(_) => true,
            };
            let below = self.open.has(id) && depth < DEEPEST;
            let below = below.then(|| self.folders.inside(id)).flatten();
            let below = below
                .map(|range| self.branch(range, depth + 1, judge))
                .unwrap_or_default();
            if fits || !below.is_empty() && self.is_searching() {
                if !fits {
                    self.view.dimmed.add(id);
                }
                ids.push(id);
                if !below.is_empty() {
                    self.inside.insert(id, below);
                }
            }
        }
        self.work.sort(&mut ids, &[]);
        ids
    }

    /// Whether an item can be missing for more than what is shown of the folder in general.
    fn is_searching(&self) -> bool {
        let ask = self.work.ask;
        !ask.filter.is_empty()
            || !ask.settings.only_types.is_empty()
            || ask.contents.is_some()
            || ask.pick.is_some()
    }
}

/// The types among a listing's own items with how many there are of each and one example, the most
/// common first: what the filter by type offers.
pub fn types(ask: &Ask) -> Vec<(String, usize, u32)> {
    let mut known: ByType<Arc<str>> = ByType::default();
    let mut counts: HashMap<Arc<str>, (usize, u32)> = HashMap::new();
    let flat = matches!(ask.shape, Shape::Flat | Shape::Timeline);
    ask.listing.each(0..ask.listing.end(), |id, item| {
        let hidden = !ask.show_hidden && (item.is_hidden() || item.is_inside_hidden());
        if hidden || !ask.show_system && item.is_system() || flat && item.is_folder() {
            return;
        }
        let label = known.of(&item, &*ask.facts, || full_type(&*ask.facts, &item).into());
        counts.entry(label).or_insert((0, id)).0 += 1;
    });
    let mut types: Vec<(String, usize, u32)> = counts
        .into_iter()
        .map(|(label, (count, id))| (label.to_string(), count, id))
        .collect();
    types.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    types
}

#[cfg(test)]
mod tests;
