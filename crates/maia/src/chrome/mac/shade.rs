//! The shadow of the glass in the toolbar. In a light window of macOS it is a little darker once a
//! list goes on beneath the toolbar, and much darker while that is dark pictures, for all of its
//! glass at once. Here it changes when the list stands still, so that scrolling costs nothing more.

use maia_ui::glass::Beneath;
use rune::{Tx, WakeKey};

use crate::app::App;
use crate::list;

const RESTS: WakeKey = WakeKey::new(13);
/// How long a list stands still before it is looked at.
const STILL: f64 = 0.12;

/// What that shadow goes by.
#[derive(Debug, Default)]
pub struct Shade {
    beneath: Beneath,
    /// Until when a list is taken to move.
    moves: f64,
}

impl Shade {
    /// What lies under the toolbar.
    pub(crate) fn beneath(&self) -> Beneath {
        self.beneath
    }

    /// A list has moved under the toolbar.
    pub(crate) fn moved(&mut self, tx: &mut Tx) {
        self.moves = tx.clock() + STILL;
        tx.wake_at_key(RESTS, self.moves);
    }
}

impl App {
    /// Looks at what lies under the toolbar once the lists stand still. Whether that is something
    /// else than before.
    pub(crate) fn poll_shade(&mut self, clock: f64) -> bool {
        // A dark window has one shadow for all
        let asks = self.look.is_mac() && !self.look.colors.dark;
        if asks && clock < self.shade.moves {
            return false;
        }
        let panels = self.panels.iter().filter(|_| asks);
        let most = panels.map(|panel| list::beneath(self, panel)).max();
        let now = most.unwrap_or_default();
        now != std::mem::replace(&mut self.shade.beneath, now)
    }
}
