//! What happens to a list where it goes under a bar.

use rune::{Color, El};

use crate::Environment;

/// The side of a list that a bar is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Content goes under something at the top.
    Top,
    /// Content goes under something at the foot.
    Bottom,
}

/// Fades and blurs content that goes under a bar, so that what is in the bar can be read and
/// nobody sees a line where the bar begins.
///
/// It lies over the content and below the glass of the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct ScrollEdge {
    side: Side,
    ground: Color,
    hard: bool,
}

impl ScrollEdge {
    /// The effect at `side` of a list whose own ground is `ground`.
    pub const fn new(side: Side, ground: Color) -> Self {
        Self {
            side,
            ground,
            hard: false,
        }
    }

    /// The bar ends at a line, for lists whose heads have to be told from what goes under them.
    pub const fn hard(self) -> Self {
        Self { hard: true, ..self }
    }

    /// `el` with the effect as its ground. It has to be as large as the bar.
    pub fn on(self, el: El, _around: Environment) -> El {
        let clear = self.ground.alpha(0.0);
        if self.hard {
            return el.fill(self.ground);
        }
        let ends = match self.side {
            Side::Top => (self.ground, clear),
            Side::Bottom => (clear, self.ground),
        };
        el.gradient(ends.0, ends.1)
    }
}
