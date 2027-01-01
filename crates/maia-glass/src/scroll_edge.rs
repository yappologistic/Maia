//! What happens to a list where it goes under a bar.

use rune::{Color, El};

use crate::Environment;
use crate::glass::encoded;
use crate::slot::{MARK, Slot};
use crate::sys::DRAWN;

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

/// How much of what goes under a bar is hidden by the colour of the list's ground.
const VEIL: f32 = 0.9;
/// How much of the list beside the bar takes part in the blur, in points.
const NEAR: f32 = 16.0;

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
    pub fn on(self, el: El, around: Environment) -> El {
        if DRAWN && !around.reduce_transparency && !around.increase_contrast {
            let ground = [self.ground.r, self.ground.g, self.ground.b].map(encoded);
            let veil = Slot::Edge {
                ground,
                share: VEIL,
            };
            return el
                .effect(MARK)
                .effect_data(veil.packed())
                .effect_bleed(NEAR)
                .effect_backdrop(true)
                .effect_backdrop_bounded(true)
                .effect_backdrop_coalesce(true)
                .effect_applies_opacity(true)
                .effect_fallback(self.ground);
        }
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
