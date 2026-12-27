//! The graph beside the history: which lane each commit sits in, and how its lines run.

use std::cmp::Reverse;
use std::collections::hash_map::Entry;
use std::collections::{BinaryHeap, HashMap};

/// Lanes that are drawn apart. Those past them share one more, drawn faint at the edge, so that
/// a history with hundreds of open branches is no wider than this.
pub const LANES: u8 = 8;

/// A set of lanes, the shared one among them. Lanes are numbered from the left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LaneSet(u16);

impl LaneSet {
    /// Whether `lane` is in it.
    pub fn has(self, lane: u8) -> bool {
        lane <= LANES && self.0 & (1 << lane) != 0
    }

    /// Whether there are none.
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The lanes in it, from the left.
    pub fn iter(self) -> impl Iterator<Item = u8> {
        (0..=LANES).filter(move |&lane| self.has(lane))
    }

    fn add(&mut self, lane: u32) {
        self.0 |= 1 << drawn(lane);
    }
}

/// One row of the graph. A commit sits in its lane; lines come in from above, leave below, or
/// pass by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// Where the commit is; [`LANES`] for the shared lane.
    pub lane: u8,
    /// A line comes down its own lane into it, from a child above.
    pub from_above: bool,
    /// Other lanes that end in it: children that sit elsewhere.
    pub joining: LaneSet,
    /// Lanes that its parents continue in. The first parent's is the commit's own; a first
    /// commit has none.
    pub leaving: LaneSet,
    /// Lanes that go by without touching it.
    pub passing: LaneSet,
}

impl Row {
    /// A row of a list that is no graph: one line down its left.
    pub(super) fn on_a_line(from_above: bool, goes_on: bool) -> Self {
        Self {
            from_above,
            leaving: LaneSet(u16::from(goes_on)),
            ..Self::default()
        }
    }

    /// How many lanes have to be drawn for it, from the left.
    pub fn width(self) -> u8 {
        let all = self.joining.0 | self.leaving.0 | self.passing.0 | 1 << self.lane;
        all.bit_width() as u8
    }
}

fn drawn(lane: u32) -> u8 {
    lane.min(u32::from(LANES)) as u8
}

/// A commit's name as a number: its first 32 digits, which are enough to tell commits apart.
pub(crate) fn id(hash: &str) -> u128 {
    u128::from_str_radix(hash.get(..32).unwrap_or(hash), 16).unwrap_or_default()
}

/// Which commit each lane is heading for, carried on from row to row. Placing a commit costs
/// the same however many lanes are open.
#[derive(Debug, Default)]
pub(crate) struct Lanes {
    /// The lanes heading for a commit, from the left.
    heading: HashMap<u128, Heading>,
    /// Lanes below `used` that head for nothing.
    free: BinaryHeap<Reverse<u32>>,
    used: u32,
    /// Lanes that are drawn and head for something, and how many of the others do.
    busy: u16,
    busy_beyond: u32,
}

#[derive(Debug)]
struct Heading {
    first: u32,
    /// The rest of them, sorted. Mostly there are none.
    others: Vec<u32>,
}

impl Lanes {
    /// Places the next commit, whose children were all placed before it.
    pub(crate) fn place(&mut self, commit: u128, parents: impl Iterator<Item = u128>) -> Row {
        let mut row = Row::default();
        let lane = if let Some(found) = self.heading.remove(&commit) {
            row.from_above = true;
            self.leave(found.first);
            for other in found.others {
                self.leave(other);
                self.free.push(Reverse(other));
                row.joining.add(other);
            }
            found.first
        } else {
            self.lowest_free()
        };
        row.lane = drawn(lane);
        row.passing = LaneSet(self.busy | u16::from(self.busy_beyond > 0) << LANES);
        let mut own_lane_free = true;
        for (nth, parent) in parents.enumerate() {
            // The first parent always goes straight down, even when another lane already heads
            // for it: the two meet at the parent, where the branch began, instead of the trunk
            // stepping sideways here.
            if nth > 0
                && let Some(there) = self.heading.get(&parent)
            {
                row.leaving.add(there.first);
                continue;
            }
            let to = if std::mem::take(&mut own_lane_free) {
                lane
            } else {
                self.lowest_free()
            };
            self.head(to, parent);
            row.leaving.add(to);
        }
        if own_lane_free {
            self.free.push(Reverse(lane));
        }
        row
    }

    /// The leftmost lane that heads for nothing. It is the caller's from here on.
    fn lowest_free(&mut self) -> u32 {
        self.free.pop().map_or_else(
            || {
                self.used += 1;
                self.used - 1
            },
            |Reverse(lane)| lane,
        )
    }

    fn head(&mut self, lane: u32, commit: u128) {
        match self.heading.entry(commit) {
            Entry::Vacant(place) => {
                place.insert(Heading {
                    first: lane,
                    others: Vec::new(),
                });
            }
            Entry::Occupied(mut place) => {
                let there = place.get_mut();
                let mut later = lane;
                if lane < there.first {
                    later = std::mem::replace(&mut there.first, lane);
                }
                let at = there.others.partition_point(|&other| other < later);
                there.others.insert(at, later);
            }
        }
        if lane < u32::from(LANES) {
            self.busy |= 1 << lane;
        } else {
            self.busy_beyond += 1;
        }
    }

    /// Takes a lane off its commit.
    fn leave(&mut self, lane: u32) {
        if lane < u32::from(LANES) {
            self.busy &= !(1 << lane);
        } else {
            self.busy_beyond -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same rules, written the plain way: a list of what each lane heads for.
    fn plainly(lanes: &mut Vec<Option<u128>>, commit: u128, parents: &[u128]) -> Row {
        let free = |lanes: &mut Vec<Option<u128>>| {
            lanes.iter().position(Option::is_none).unwrap_or_else(|| {
                lanes.push(None);
                lanes.len() - 1
            })
        };
        let hits: Vec<usize> = (0..lanes.len())
            .filter(|&at| lanes[at] == Some(commit))
            .collect();
        let lane = hits.first().copied().unwrap_or_else(|| free(lanes));
        for &hit in &hits {
            lanes[hit] = None;
        }
        let mut row = Row {
            lane: drawn(lane as u32),
            from_above: !hits.is_empty(),
            ..Row::default()
        };
        for &hit in hits.iter().skip(1) {
            row.joining.add(hit as u32);
        }
        for (at, _) in lanes.iter().enumerate().filter(|(_, l)| l.is_some()) {
            row.passing.add(at as u32);
        }
        for (nth, &parent) in parents.iter().enumerate() {
            let there = lanes.iter().position(|&l| l == Some(parent));
            let to = match there {
                Some(there) if nth > 0 => there,
                _ => {
                    let to = if lanes[lane].is_none() {
                        lane
                    } else {
                        free(lanes)
                    };
                    lanes[to] = Some(parent);
                    to
                }
            };
            row.leaving.add(to as u32);
        }
        row
    }

    #[test]
    fn a_branch_leaves_its_trunk_and_comes_back() {
        let mut lanes = Lanes::default();
        // 5 merges 4 and 3; both grew from 2, which grew from 1.
        let rows = [
            (5, vec![4, 3]),
            (4, vec![2]),
            (3, vec![2]),
            (2, vec![1]),
            (1, vec![]),
        ]
        .map(|(commit, parents)| lanes.place(commit, parents.into_iter()));
        let set = |lanes: &[u32]| {
            let mut set = LaneSet::default();
            for &lane in lanes {
                set.add(lane);
            }
            set
        };
        let row = |lane, from_above, joining: &[u32], leaving: &[u32], passing: &[u32]| Row {
            lane,
            from_above,
            joining: set(joining),
            leaving: set(leaving),
            passing: set(passing),
        };
        assert_eq!(rows[0], row(0, false, &[], &[0, 1], &[]));
        assert_eq!(rows[1], row(0, true, &[], &[0], &[1]));
        assert_eq!(rows[2], row(1, true, &[], &[1], &[0]));
        assert_eq!(rows[3], row(0, true, &[1], &[0], &[]));
        assert_eq!(rows[4], row(0, true, &[], &[], &[]));
        assert_eq!(rows.map(Row::width), [2, 2, 2, 2, 1]);
    }

    #[test]
    fn any_history_is_placed_by_the_plain_rules() {
        // A small generator of its own, so the histories are the same every time.
        let mut seed = 7_u64;
        let mut next = move |below: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % below
        };
        for spread in [2, 6, 40] {
            let (mut quick, mut plain) = (Lanes::default(), Vec::new());
            let mut widest = 0;
            for commit in (1..2000_u64).rev() {
                let count = [0, 1, 1, 1, 1, 1, 2, 2, 3][next(9) as usize];
                let mut parents: Vec<u128> = Vec::new();
                for _ in 0..count {
                    let parent = commit.saturating_sub(1 + next(spread));
                    if parent > 0 && !parents.contains(&parent.into()) {
                        parents.push(parent.into());
                    }
                }
                let row = quick.place(commit.into(), parents.iter().copied());
                assert_eq!(row, plainly(&mut plain, commit.into(), &parents));
                widest = widest.max(row.width());
            }
            assert!(spread < 40 || widest == LANES + 1, "lanes past the last");
        }
    }

    #[test]
    fn names_of_either_length_are_told_apart() {
        let long = "a".repeat(64);
        assert_ne!(id(&long), id(&"b".repeat(40)));
        assert_eq!(id("not a hash"), 0);
    }
}
