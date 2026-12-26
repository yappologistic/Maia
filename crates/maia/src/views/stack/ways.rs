//! Cards on their way to where they belong.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use rune::{El, Tween};

use super::row::Row;
use crate::tab::Tab;

/// How long a card moves after a key. By the time the next one can come the row stands.
const TIME: Duration = Duration::from_millis(110);
/// How much of its way a card has behind it in the first picture, so that the key is answered
/// there and then.
const AT_ONCE: f32 = 0.4;

/// Where the cards of one stack go.
#[derive(Default)]
pub struct Ways(RefCell<Standing>);

#[derive(Default)]
struct Standing {
    /// What the row was drawn for: what was read of a folder, and the size of a card. A card only
    /// moves among those of the same row.
    row: (u64, f32),
    cards: HashMap<u32, Way>,
}

/// The way of one card.
struct Way {
    from: [f32; 2],
    to: [f32; 2],
    since: Instant,
    moves: Tween<[f32; 2]>,
}

fn between([x, y]: [f32; 2], [to_x, to_y]: [f32; 2], part: f32) -> [f32; 2] {
    [x + (to_x - x) * part, y + (to_y - y) * part]
}

impl Way {
    fn standing(at: [f32; 2]) -> Self {
        Self {
            from: at,
            to: at,
            since: Instant::now(),
            moves: Tween::linear(at, at, Duration::ZERO),
        }
    }

    /// The way from where this one is now.
    fn on(&self, to: [f32; 2]) -> Self {
        let passed = self.since.elapsed().as_secs_f32() / TIME.as_secs_f32();
        let now = between(self.from, self.to, passed.min(1.0));
        let from = between(now, to, AT_ONCE);
        Self {
            from,
            to,
            since: Instant::now(),
            moves: Tween::linear(from, to, TIME),
        }
    }
}

impl Ways {
    /// Sends the cards of `tab` that can be seen to their places in `row`. Those that come into
    /// sight are there at once.
    pub(super) fn send(&self, tab: &Tab, row: &Row, cards: &[(u32, [f32; 2])], still: bool) {
        let mut standing = self.0.borrow_mut();
        let now = (tab.reads(), row.side);
        let mut last = std::mem::take(&mut standing.cards);
        if standing.row != now || still {
            standing.row = now;
            last.clear();
        }
        let way = |(id, to): &(u32, [f32; 2])| {
            let way = match last.remove(id) {
                Some(way) if way.to.map(f32::to_bits) == to.map(f32::to_bits) => way,
                Some(way) => way.on(*to),
                None => Way::standing(*to),
            };
            (*id, way)
        };
        standing.cards = cards.iter().map(way).collect();
    }

    /// `card`, the one of `id`, on its way.
    pub(super) fn moves(&self, id: u32, card: El) -> El {
        match self.0.borrow().cards.get(&id) {
            Some(way) => card.live_offset(&way.moves),
            None => card,
        }
    }
}
