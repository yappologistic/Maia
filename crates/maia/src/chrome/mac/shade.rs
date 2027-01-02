//! The shadow of the glass in the toolbar. In a light window of macOS it is more than twice as dark
//! while pictures lie under the toolbar, for all of its glass at once. Of text and white sheets
//! hardly anything is seen through the veil there, and the shadow stays as it is.

use rune::{Tx, WakeKey};

use crate::app::App;

const RESTS: WakeKey = WakeKey::new(13);
/// How long a list stands still before its shadow is looked at: nothing is done for it while the
/// list moves.
const STILL: f64 = 0.12;
/// How much of the toolbar lies over black where its shadow is the darkest, or twice as much of it
/// over a middle grey. Read from a folder of pictures and one of letters in Finder.
const MOST: f32 = 0.16;
/// A change that nobody sees.
const SAME: f32 = 0.05;

/// The state of that shadow.
#[derive(Debug, Default)]
pub struct Shade {
    /// From 0, as it is over the empty window, to 1.
    share: f32,
    /// Until when a list is taken to move.
    moves: f64,
}

impl Shade {
    /// How dark it is, from 0 to 1.
    pub(crate) fn share(&self) -> f32 {
        self.share
    }

    /// A list has moved under the toolbar.
    pub(crate) fn moved(&mut self, tx: &mut Tx) {
        self.moves = tx.clock() + STILL;
        tx.wake_at_key(RESTS, self.moves);
    }
}

impl App {
    /// Looks at what lies under the toolbar once the lists stand still. Whether its shadow changes.
    pub(crate) fn poll_shade(&mut self, clock: f64) -> bool {
        let is_light = self.look.is_mac() && !self.look.colors.dark;
        if is_light && clock < self.shade.moves {
            return false;
        }
        let under = self
            .panels
            .iter()
            .map(|panel| crate::list::dark_under(self, panel));
        let share = if is_light {
            (under.fold(0.0, f32::max) / MOST).min(1.0)
        } else {
            0.0
        };
        // Nothing at all is always reached, and so is all of it
        let changes = (share - self.shade.share).abs() > SAME
            || (share.fract() == 0.0 && share.total_cmp(&self.shade.share).is_ne());
        if changes {
            self.shade.share = share;
        }
        changes
    }
}
