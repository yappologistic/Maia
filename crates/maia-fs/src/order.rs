//! Putting a listing's items in order, a million of them in a blink.
//!
//! What decides most comparisons is worked out once for each item and kept beside its number in 32
//! bytes, so a sort reads memory in a row. Only names that begin alike are looked up again.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::Path;

use maia_base::{names, work};

use crate::facts::{ByType, Facts};
use crate::listing::{Item, Listing};
use crate::look::{Folders, SortKey};
use crate::marks::Marks;

/// How to order.
pub(crate) struct Order<'a> {
    pub(crate) listing: &'a Listing,
    pub(crate) facts: &'a dyn Facts,
    pub(crate) key: SortKey,
    pub(crate) desc: bool,
    pub(crate) folders: Folders,
    /// Items that stay before all others.
    pub(crate) pinned: &'a Marks,
    /// Items that come next.
    pub(crate) recent: &'a Marks,
}

/// Fits of a search that differ by less than this are as good as each other.
const TIER: i32 = 25;

/// An item to be sorted.
#[derive(Clone, Copy, Debug)]
struct Entry {
    /// Its first letters.
    name: u128,
    /// The value sorted by.
    value: u64,
    /// What goes before everything else: how well it fits, pinned, recent, folders.
    first: u32,
    id: u32,
}

/// The value of an item: a number, a text that is given one once all are known, or none, which goes
/// last whichever way round.
enum Value {
    Number(u64),
    Text(String),
    None,
}

/// Below this many items a thread more is not worth starting.
const FEW: usize = 16_384;

impl Order<'_> {
    /// Sorts `ids`. `scores` are how well each fits a search, or empty when nothing is searched.
    pub(crate) fn sort(&self, ids: &mut [u32], scores: &[i32]) {
        if ids.len() < 2 {
            return;
        }
        let parts = work::split(ids.len() as u32, FEW as u32, |range| {
            let range = range.start as usize..range.end as usize;
            let scores = scores.get(range.clone()).unwrap_or_default();
            self.entries(ids.get(range).unwrap_or_default(), scores)
        });
        let mut entries = Vec::with_capacity(ids.len());
        let mut texts = Vec::new();
        for (part, part_texts) in parts {
            texts.extend(
                part_texts
                    .into_iter()
                    .map(|(at, text)| (at + entries.len(), text)),
            );
            entries.extend(part);
        }
        place_texts(&mut entries, &texts);
        if self.desc {
            for entry in &mut entries {
                entry.value = !entry.value;
                entry.name = !entry.name;
            }
        }
        sort(&mut entries, &|a, b| self.compare(a, b), work::threads(8));
        for (id, entry) in ids.iter_mut().zip(&entries) {
            *id = entry.id;
        }
    }

    fn entries(&self, ids: &[u32], scores: &[i32]) -> (Vec<Entry>, Vec<(usize, String)>) {
        let mut types = ByType::default();
        let mut texts = Vec::new();
        let mut entries = Vec::with_capacity(ids.len());
        for (at, &id) in ids.iter().enumerate() {
            let Some(item) = self.listing.item(id) else {
                continue;
            };
            let value = self.value(&item, &mut types);
            let missing = matches!(value, Value::None);
            // A name is a good fit at 200 and a bad one at -60.
            let tier = scores
                .get(at)
                .map_or(0, |score| 1_000 - (score / TIER).clamp(-999, 999));
            let later = [
                !self.pinned.has(id),
                !self.recent.has(id),
                match self.folders {
                    Folders::First => !item.is_folder(),
                    Folders::Last => item.is_folder(),
                    Folders::Among => false,
                },
                missing,
            ];
            let first = later.iter().fold(tier.unsigned_abs(), |sum, &later| {
                sum << 1 | u32::from(later)
            });
            entries.push(Entry {
                name: names::natural_start(item.name()),
                value: if let Value::Number(number) = value {
                    number
                } else {
                    0
                },
                first,
                id,
            });
            if let Value::Text(text) = value {
                texts.push((entries.len() - 1, text));
            }
        }
        (entries, texts)
    }

    fn value(&self, item: &Item<'_>, types: &mut ByType<String>) -> Value {
        let path = || item.path(self.listing.root());
        let time = |time: Option<i64>| Value::Number(time.unwrap_or(0).cast_unsigned() ^ (1 << 63));
        let total = || self.facts.total(&path).unwrap_or_default();
        let text = |text: Option<String>| text.map_or(Value::None, Value::Text);
        match self.key {
            SortKey::Type if !self.listing.root().is_absolute() => text(
                self.facts
                    .room(&path)
                    .map(|room| room.system.to_lowercase()),
            ),
            // The list of the drives is of no folder. How large they are is known, and adding
            // up what is on them would take hours.
            SortKey::Size if !self.listing.root().is_absolute() => {
                Value::Number(self.facts.room(&path).unwrap_or_default().total)
            }
            SortKey::Usage if !self.listing.root().is_absolute() => {
                let room = self.facts.room(&path).unwrap_or_default();
                let used = u128::from(room.total.saturating_sub(room.free));
                let share = (used * 10_000).checked_div(room.total.into());
                Value::Number(share.unwrap_or_default().try_into().unwrap_or_default())
            }
            SortKey::Folders | SortKey::Files if !self.listing.root().is_absolute() => {
                Value::Number(0)
            }
            SortKey::Name if !self.listing.root().is_absolute() => Value::Number(letter(&path())),
            SortKey::Type => {
                Value::Text(types.of(item, self.facts, || self.facts.short_type_name(item)))
            }
            SortKey::Size | SortKey::Usage => Value::Number(if item.is_folder() {
                total().size
            } else {
                item.size()
            }),
            SortKey::Modified => time(item.modified()),
            SortKey::Created => time(item.created()),
            SortKey::Accessed => time(item.accessed()),
            SortKey::Folders if item.is_folder() => Value::Number(total().folders),
            SortKey::Files if item.is_folder() => Value::Number(total().files),
            SortKey::Name | SortKey::Folders | SortKey::Files => Value::Number(0),
            SortKey::Deleted => time(
                self.facts
                    .trashed(&path)
                    .and_then(|trashed| trashed.deleted),
            ),
            SortKey::Original => {
                let original = self.facts.trashed(&path).map(|trashed| trashed.original);
                text(original.map(|path| path.to_string_lossy().into_owned()))
            }
            SortKey::Tags => text(self.facts.leading_tag(&path).map(|tag| {
                // Colour labels before words.
                let label = crate::tags::label(&tag).unwrap_or(crate::tags::LABELS.len());
                format!("{label}{}", tag.to_lowercase())
            })),
            SortKey::Taken | SortKey::Dimensions | SortKey::Duration | SortKey::Colour => self
                .facts
                .inside(item, &path, self.key)
                .map_or(Value::None, Value::Number),
        }
    }

    fn compare(&self, a: &Entry, b: &Entry) -> Ordering {
        a.first
            .cmp(&b.first)
            .then_with(|| a.value.cmp(&b.value))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| {
                let (Some(x), Some(y)) = (self.listing.item(a.id), self.listing.item(b.id)) else {
                    return Ordering::Equal;
                };
                let order = names::natural(x.name(), y.name());
                if self.desc { order.reverse() } else { order }
            })
            // The same name in two folders.
            .then_with(|| a.id.cmp(&b.id))
    }
}

/// The place in the alphabet of the letter of a drive, as people look for drives: C before D,
/// whatever their names are. A drive without a letter goes after all that have one.
fn letter(drive: &Path) -> u64 {
    let drive = drive.as_os_str().as_encoded_bytes();
    match drive.strip_suffix(b"\\").unwrap_or(drive) {
        [letter, b':'] if letter.is_ascii_alphabetic() => letter.to_ascii_uppercase().into(),
        _ => u64::MAX,
    }
}

/// Gives each text its place among all of them as its number.
fn place_texts(entries: &mut [Entry], texts: &[(usize, String)]) {
    if texts.is_empty() {
        return;
    }
    // Most are among a few: types, tags.
    let all: HashSet<&str> = texts.iter().map(|(_, text)| text.as_str()).collect();
    let mut all: Vec<&str> = all.into_iter().collect();
    all.sort_unstable();
    for (at, text) in texts {
        if let Some(entry) = entries.get_mut(*at) {
            entry.value = all.partition_point(|&other| other < text.as_str()) as u64;
        }
    }
}

/// Sorts with several threads: each half is told apart by the middle item, then sorted by itself.
fn sort<T: Send>(all: &mut [T], compare: &(impl Fn(&T, &T) -> Ordering + Sync), threads: usize) {
    if threads < 2 || all.len() < FEW {
        all.sort_unstable_by(compare);
        return;
    }
    let (low, _, high) = all.select_nth_unstable_by(all.len() / 2, compare);
    let half = threads / 2;
    let (low, high) = (
        || sort(low, compare, half),
        || sort(high, compare, threads - half),
    );
    work::both(low, high);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_threads_sort_as_one_does() {
        // Numbers in no order, many of them twice.
        let mut all: Vec<u64> = (0..100_000_u64).map(|n| n * 48_271 % 65_537).collect();
        let mut once = all.clone();
        once.sort_unstable();
        sort(&mut all, &u64::cmp, 5);
        assert_eq!(all, once);
    }

    #[test]
    fn an_entry_stays_small() {
        assert_eq!(size_of::<Entry>(), 32);
    }
}
