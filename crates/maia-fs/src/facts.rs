//! What is known of files beyond what a listing holds, as whoever knows it answers.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::listing::Item;
use crate::look::SortKey;
use crate::stats::Total;

/// Makes an item's path, for answers that need it.
pub type Path<'a> = &'a dyn Fn() -> PathBuf;

/// Where something in the trash was, and since when it is there, in nanoseconds since 1970.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trashed {
    /// Its path before.
    pub original: PathBuf,
    /// When it was moved.
    pub deleted: Option<i64>,
}

/// The room on a drive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Room {
    /// Bytes in all.
    pub total: u64,
    /// Bytes free.
    pub free: u64,
    /// Its file system.
    pub system: String,
    /// Whether it is mounted; the rest is not known otherwise.
    pub mounted: bool,
}

/// Answers from any thread, at once and with what is known by now: it never reads a disk to do so.
pub trait Facts: Send + Sync {
    /// What is in a folder, once added up.
    fn total(&self, path: Path<'_>) -> Option<Total> {
        let _ = path;
        None
    }

    /// Whether the item has this tag, in any case.
    fn has_tag(&self, path: Path<'_>, tag: &str) -> bool {
        let _ = (path, tag);
        false
    }

    /// The tag the item is sorted by.
    fn leading_tag(&self, path: Path<'_>) -> Option<String> {
        let _ = path;
        None
    }

    /// The site a download came from.
    fn site(&self, path: Path<'_>) -> Option<String> {
        let _ = path;
        None
    }

    /// A picture's or film's value for one of the orders that come from inside the file. For
    /// [`SortKey::Taken`] that is seconds since 1970, moved up by half the range.
    fn inside(&self, item: &Item<'_>, path: Path<'_>, key: SortKey) -> Option<u64> {
        let _ = (item, path, key);
        None
    }

    /// Where something in the trash comes from.
    fn trashed(&self, path: Path<'_>) -> Option<Trashed> {
        let _ = path;
        None
    }

    /// The room on the drive an item stands for.
    fn room(&self, path: Path<'_>) -> Option<Room> {
        let _ = path;
        None
    }

    /// What the item's type is called in full, such as "PNG image".
    fn type_name(&self, item: &Item<'_>) -> String {
        let _ = item;
        String::new()
    }

    /// What the Type column says.
    fn short_type_name(&self, item: &Item<'_>) -> String {
        let _ = item;
        String::new()
    }

    /// Whether the whole name makes the type, as with `Makefile`, and not its extension.
    fn is_named(&self, name: &[u8]) -> bool {
        let _ = name;
        false
    }
}

/// A moment as [`Facts::inside`] gives it, so that times before 1970 sort before later ones.
pub fn taken_key(seconds: i64) -> u64 {
    seconds.cast_unsigned() ^ (1 << 63)
}

/// The moment again.
pub(crate) fn taken_seconds(key: u64) -> i64 {
    (key ^ (1 << 63)).cast_signed()
}

/// Knows nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct Nothing;

impl Facts for Nothing {}

/// What the filter by type calls the item's type.
pub(crate) fn full_type(facts: &dyn Facts, item: &Item<'_>) -> String {
    item.special()
        .map_or_else(|| facts.type_name(item), str::to_owned)
}

/// Something worked out from an item's type, once for each type rather than for each item. There
/// are few types, and asking for one is slow.
#[derive(Debug)]
pub(crate) struct ByType<T> {
    /// By extension: what holds for folders, for programs, and for other files.
    known: HashMap<Box<[u8]>, [Option<T>; 3]>,
}

impl<T> Default for ByType<T> {
    fn default() -> Self {
        Self {
            known: HashMap::new(),
        }
    }
}

impl<T: Clone> ByType<T> {
    /// Extensions remembered. A folder with more has names that end in numbers.
    const MOST: usize = 4_096;

    /// What `work_out` gives for the item, or gave for one of the same type.
    pub(crate) fn of(&mut self, item: &Item<'_>, facts: &dyn Facts, work_out: impl Fn() -> T) -> T {
        if facts.is_named(item.name()) || item.special().is_some() {
            return work_out();
        }
        let extension = item.extension();
        let which = match () {
            () if item.is_folder() => 0,
            () if item.is_program() => 1,
            () => 2,
        };
        if let Some(known) = self
            .known
            .get(extension)
            .and_then(|all| all.get(which)?.as_ref())
        {
            return known.clone();
        }
        let made = work_out();
        if self.known.len() >= Self::MOST {
            self.known.clear();
        }
        let all = self.known.entry(extension.into()).or_default();
        if let Some(slot) = all.get_mut(which) {
            *slot = Some(made.clone());
        }
        made
    }
}
