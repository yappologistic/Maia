//! The groups a list is shown in: what each is called, and which come first.

use std::collections::HashMap;

use maia_base::time;

use crate::facts::{ByType, Facts, Room, taken_seconds};
use crate::listing::{Item, Listing};
use crate::look::{GroupBy, SortKey};

/// Items that go together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Group {
    pub(crate) label: String,
    pub(crate) items: Vec<u32>,
}

const DATES: [&str; 10] = [
    "Today",
    "Yesterday",
    "Earlier this week",
    "Last week",
    "Earlier this month",
    "Last month",
    "Earlier this year",
    "Last year",
    "Older",
    "Unknown",
];
const NAMES: [&str; 4] = ["A – H", "I – P", "Q – Z", "Other"];
const SIZES: [&str; 7] = [
    "Folders",
    "Empty",
    "Tiny (< 16 KB)",
    "Small (< 1 MB)",
    "Medium (< 128 MB)",
    "Large (< 1 GB)",
    "Huge (≥ 1 GB)",
];
const COUNTS: [&str; 7] = [
    "1000+ items",
    "100 – 999 items",
    "10 – 99 items",
    "1 – 9 items",
    "Empty",
    "Not counted yet",
    "Files",
];
const SHARES: [&str; 4] = ["Over half", "10 – 50%", "1 – 10%", "< 1%"];
const FREE: [&str; 6] = [
    "Under 1 GB free",
    "1 – 10 GB free",
    "10 – 100 GB free",
    "Over 100 GB free",
    "Unknown",
    "Not mounted",
];
const FULL: [&str; 5] = [
    "Nearly full (90%+)",
    "Over half full",
    "Under half full",
    "Unknown",
    "Not mounted",
];
/// The names of the months.
pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// What the items without one are under when grouped by tag.
pub const NO_TAGS: &str = "No tags";
/// What pictures without a date are under.
pub const NO_DATE: &str = "No date";
/// What files that say nothing of where they came from are under.
pub const NO_ORIGIN: &str = "Unknown";

/// The group of one item.
enum Label {
    /// One of a fixed list, by its place there.
    Fixed(usize),
    /// Any other, and what it is sorted by before its text.
    Named(i64, String),
}

/// Today and the days of files, on the local calendar.
struct Days {
    today: i64,
    now: time::Local,
    /// By quarter hours: every zone's midnight falls on one, so each has one date.
    seen: HashMap<i64, (i64, i32, i32)>,
}

impl Days {
    fn new(now: i64) -> Self {
        Self {
            today: time::local_day(now),
            now: time::local(now),
            seen: HashMap::new(),
        }
    }

    /// Which of [`DATES`] a time in nanoseconds falls under.
    fn group(&mut self, at: Option<i64>) -> usize {
        let Some(at) = at else { return 9 };
        let seconds = at.div_euclid(1_000_000_000);
        let &mut (day, year, month) =
            self.seen.entry(seconds.div_euclid(900)).or_insert_with(|| {
                let local = time::local(seconds);
                (time::local_day(seconds), local.year, local.month as i32)
            });
        let weekday = i64::from(self.now.weekday);
        let (this_year, this_month) = (self.now.year, self.now.month as i32);
        match self.today - day {
            ..=0 => 0,
            1 => 1,
            days if days <= weekday => 2,
            days if days <= weekday + 7 => 3,
            _ if (year, month) == (this_year, this_month) => 4,
            _ if (this_year * 12 + this_month) - (year * 12 + month) == 1 => 5,
            _ if year == this_year => 6,
            _ if year == this_year - 1 => 7,
            _ => 8,
        }
    }
}

/// Sorts items into groups; inside each they stay in the order they come in.
pub(crate) struct Grouping<'a> {
    pub(crate) listing: &'a Listing,
    pub(crate) facts: &'a dyn Facts,
    pub(crate) by: GroupBy,
    /// Has groups by name or type go the other way round.
    pub(crate) desc: bool,
    /// Seconds since 1970.
    pub(crate) now: i64,
}

impl Grouping<'_> {
    pub(crate) fn groups(&self, ids: &[u32]) -> Vec<Group> {
        let fixed = self.fixed();
        let mut fixed_groups: Vec<Vec<u32>> = vec![Vec::new(); fixed.len()];
        let mut named: HashMap<(i64, String), Vec<u32>> = HashMap::new();
        let mut days = Days::new(self.now);
        let mut types = ByType::default();
        let sizes = if self.by == GroupBy::Usage {
            self.sum(ids)
        } else {
            0
        };
        for &id in ids {
            let Some(item) = self.listing.item(id) else {
                continue;
            };
            match self.label(&item, &mut days, &mut types, sizes) {
                Label::Fixed(at) => {
                    if let Some(group) = fixed_groups.get_mut(at) {
                        group.push(id);
                    }
                }
                Label::Named(rank, label) => named.entry((rank, label)).or_default().push(id),
            }
        }
        let mut named: Vec<_> = named.into_iter().collect();
        named.sort_by_cached_key(|((rank, label), _)| (*rank, label.to_lowercase(), label.clone()));
        let fixed = fixed
            .iter()
            .zip(fixed_groups)
            .filter(|(_, items)| !items.is_empty());
        let fixed = fixed.map(|(&label, items)| Group {
            label: label.to_owned(),
            items,
        });
        let named = named
            .into_iter()
            .map(|((_, label), items)| Group { label, items });
        let mut groups: Vec<Group> = fixed.chain(named).collect();
        if self.desc && matches!(self.by, GroupBy::Name | GroupBy::Type) {
            groups.reverse();
        }
        groups
    }

    fn fixed(&self) -> &'static [&'static str] {
        match self.by {
            GroupBy::Name => &NAMES,
            GroupBy::Modified | GroupBy::Created | GroupBy::Accessed | GroupBy::Deleted => &DATES,
            GroupBy::Size => &SIZES,
            GroupBy::TotalItems => &COUNTS,
            GroupBy::Usage => &SHARES,
            GroupBy::FreeSpace => &FREE,
            GroupBy::PercentFull => &FULL,
            GroupBy::None
            | GroupBy::Type
            | GroupBy::Original
            | GroupBy::FileSystem
            | GroupBy::Tag
            | GroupBy::Taken
            | GroupBy::Origin => &[],
        }
    }

    /// Whether the list is that of the drives, which is of no folder. What is on a drive is
    /// known, and adding it up would take hours.
    fn is_of_drives(&self) -> bool {
        !self.listing.root().is_absolute()
    }

    fn size(&self, item: &Item<'_>) -> u64 {
        if item.is_folder() && !self.is_of_drives() {
            let total = self.facts.total(&|| item.path(self.listing.root()));
            total.map_or(0, |total| total.size)
        } else {
            item.size()
        }
    }

    fn sum(&self, ids: &[u32]) -> u64 {
        ids.iter()
            .filter_map(|&id| self.listing.item(id))
            .map(|item| self.size(&item))
            .sum()
    }

    fn label(
        &self,
        item: &Item<'_>,
        days: &mut Days,
        types: &mut ByType<String>,
        sizes: u64,
    ) -> Label {
        let path = || item.path(self.listing.root());
        let unknown = || Label::Named(1, "Unknown".into());
        match self.by {
            GroupBy::None => Label::Named(0, String::new()),
            GroupBy::Type if !self.is_of_drives() => {
                let label = types.of(item, self.facts, || self.facts.short_type_name(item));
                Label::Named(i64::from(!item.is_folder()), label)
            }
            GroupBy::FileSystem | GroupBy::Type => {
                let system = self.facts.room(&path).map(|room| room.system);
                let system = system.filter(|system| !system.is_empty());
                system.map_or_else(unknown, |system| Label::Named(0, system))
            }
            GroupBy::Original => {
                let trashed = self.facts.trashed(&path);
                let folder = trashed.as_ref().and_then(|it| it.original.parent());
                folder.map_or_else(unknown, |f| Label::Named(0, maia_base::names::shown(f)))
            }
            GroupBy::Tag => {
                // An item shows once, under the tag it sorts by.
                let Some(tag) = self.facts.leading_tag(&path) else {
                    return Label::Named(99, NO_TAGS.into());
                };
                let place = crate::tags::label(&tag).unwrap_or(crate::tags::LABELS.len());
                Label::Named(place as i64, tag)
            }
            GroupBy::Taken => {
                let taken = self.facts.inside(item, &path, SortKey::Taken);
                taken.map_or(Label::Named(i64::MAX, NO_DATE.into()), month)
            }
            GroupBy::Origin if item.is_folder() => Label::Named(0, "Folders".into()),
            GroupBy::Origin => match self.facts.site(&path) {
                Some(site) => Label::Named(1, site),
                None => Label::Named(2, NO_ORIGIN.into()),
            },
            GroupBy::Name => Label::Fixed(match item.name().first().map(u8::to_ascii_lowercase) {
                Some(b'a'..=b'h') => 0,
                Some(b'i'..=b'p') => 1,
                Some(b'q'..=b'z') => 2,
                _ => 3,
            }),
            GroupBy::Modified => Label::Fixed(days.group(item.modified())),
            GroupBy::Created => Label::Fixed(days.group(item.created())),
            GroupBy::Accessed => Label::Fixed(days.group(item.accessed())),
            GroupBy::Deleted => {
                let trashed = self.facts.trashed(&path);
                Label::Fixed(days.group(trashed.and_then(|trashed| trashed.deleted)))
            }
            GroupBy::Size if item.is_folder() => Label::Fixed(0),
            GroupBy::Size => Label::Fixed(by_size(item.size())),
            GroupBy::TotalItems if !item.is_folder() => Label::Fixed(6),
            GroupBy::TotalItems => {
                let total = self.facts.total(&path);
                Label::Fixed(by_count(total.map(|total| total.files + total.folders)))
            }
            GroupBy::Usage => Label::Fixed(match self.size(item) as f64 / sizes.max(1) as f64 {
                0.5.. => 0,
                0.1.. => 1,
                0.01.. => 2,
                _ => 3,
            }),
            GroupBy::FreeSpace => Label::Fixed(by_free(self.facts.room(&path).as_ref())),
            GroupBy::PercentFull => Label::Fixed(by_use(self.facts.room(&path).as_ref())),
        }
    }
}

// Which of the groups that are always the same ones it goes in: the place of its name in the lists above.

/// Which of [`SIZES`] a file of `size` bytes goes in.
fn by_size(size: u64) -> usize {
    match size {
        0 => 1,
        ..16_000 => 2,
        ..1_000_000 => 3,
        ..128_000_000 => 4,
        ..1_000_000_000 => 5,
        _ => 6,
    }
}

/// Which of [`COUNTS`] a folder with `items` in it goes in.
fn by_count(items: Option<u64>) -> usize {
    match items {
        None => 5,
        Some(0) => 4,
        Some(..10) => 3,
        Some(..100) => 2,
        Some(..1_000) => 1,
        Some(_) => 0,
    }
}

/// Which of [`FREE`] a drive with this room goes in.
fn by_free(room: Option<&Room>) -> usize {
    match room {
        None => 4,
        Some(room) if !room.mounted => 5,
        Some(room) => match room.free {
            ..1_000_000_000 => 0,
            ..10_000_000_000 => 1,
            ..100_000_000_000 => 2,
            _ => 3,
        },
    }
}

/// Which of [`FULL`] it goes in.
fn by_use(room: Option<&Room>) -> usize {
    match room {
        Some(room) if !room.mounted => 4,
        Some(room) if room.total > 0 => {
            match room.total.saturating_sub(room.free) as f64 / room.total as f64 {
                0.9.. => 0,
                0.5.. => 1,
                _ => 2,
            }
        }
        _ => 3,
    }
}

/// Months, the newest first: photos span years, and a day's group would hold a handful.
fn month(taken: u64) -> Label {
    let local = time::local(taken_seconds(taken));
    let name = MONTHS
        .get(local.month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or_default();
    let rank = -(i64::from(local.year) * 12 + i64::from(local.month));
    Label::Named(rank, format!("{name} {}", local.year))
}
