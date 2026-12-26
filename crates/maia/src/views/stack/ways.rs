//! Cards on their way to where they belong.

use std::cell::RefCell;
use std::collections::HashMap;

use rune::{Curve, Easing, El, Live};

use super::row::Row;
use crate::tab::Tab;

/// How a card gets to its place. All else is there in the first frame, and the row stands before
/// the next key can come.
const MOTION: Curve = Curve::tween(0.12, Easing::EASE_OUT);

/// Where the cards of one stack go.
#[derive(Default)]
pub struct Ways(RefCell<Standing>);

#[derive(Default)]
struct Standing {
    /// What the row was drawn for: what was read of a folder, and the size of a card. A card only
    /// moves among those of the same row.
    row: (u64, f32),
    cards: HashMap<u32, Live<[f32; 2]>>,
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
        standing.cards = cards
            .iter()
            .map(|(id, place)| {
                let way = last.remove(id).unwrap_or_else(|| Live::new(*place));
                way.set(*place);
                (*id, way)
            })
            .collect();
    }

    /// `card`, the one of `id`, on its way.
    pub(super) fn moves(&self, id: u32, card: El) -> El {
        match self.0.borrow().cards.get(&id) {
            Some(way) => card.live_offset(way.smooth_with(MOTION)),
            None => card,
        }
    }
}
