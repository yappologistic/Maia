/// Slices for single items: past eight, colours can't be told apart.
const SLICES: usize = 8;
/// A smaller share than this would be a sliver.
const SMALLEST: f32 = 0.015;

/// What a slice or a block stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// The item in this row.
    Row(usize),
    /// All those too small for a place of their own.
    Others,
}

/// A slice of the ring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slice {
    /// What it stands for.
    pub key: Key,
    /// Where it starts, as a share of the circle from the top on.
    pub start: f32,
    /// Its own share.
    pub share: f32,
}

/// The shares of what is in a folder, clockwise in the order of the rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ring {
    /// The slices.
    pub slices: Vec<Slice>,
    /// Bytes in the slice of the others.
    pub others_size: u64,
    /// Items in it.
    pub others: usize,
}

impl Ring {
    pub(super) fn new(sizes: impl Iterator<Item = (usize, u64)>, total: u64) -> Self {
        let mut ring = Self::default();
        let mut start = 0.0;
        let mut add = |key: Key, share: f32| {
            let slice = Slice { key, start, share };
            start += share;
            slice
        };
        for (row, size) in sizes.filter(|&(_, size)| size > 0) {
            let share = size as f32 / total.max(1) as f32;
            if ring.slices.len() < SLICES && share >= SMALLEST {
                ring.slices.push(add(Key::Row(row), share));
            } else {
                ring.others_size = ring.others_size.saturating_add(size);
                ring.others += 1;
            }
        }
        if ring.others > 0 {
            let share = ring.others_size as f32 / total.max(1) as f32;
            ring.slices.push(add(Key::Others, share));
        }
        ring
    }
}

/// A share as it is written: whole numbers, "<1%" for a sliver, nothing for nothing.
pub fn percent(share: f32) -> String {
    if share <= 0.0 {
        String::new()
    } else if share < 0.01 {
        "<1%".into()
    } else {
        format!("{:.0}%", share * 100.0)
    }
}
