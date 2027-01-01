//! What happens to a list where it goes under a bar.

use rune::{Color, El};

use crate::Environment;
use crate::glass::encoded;
use crate::model::Rgb;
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

/// How much of the list beside a bar that ends at a line takes part in the blur, in points.
const NEAR: f32 = 16.0;
/// How far past the bar a veil without a line goes, in points.
const TAIL: f32 = 32.0;

/// What a bar lays over the content that goes under it: a blur of it, and most of the colour of
/// its ground. Read from macOS 26: content of five kinds under a bar at the top and one at the foot,
/// light and dark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Veil {
    pub ground: Rgb,
    /// How much of the content the ground hides where there is the most of it.
    pub share: f32,
    pub side: Side,
    pub hard: bool,
    /// Where the bar ends, in pixels from the side of the window it is at.
    pub end: f32,
    pub scale: f32,
}

/// The veil gets fainter as the edge of a step does that is blurred with a bell curve this wide,
/// in points.
pub(crate) const FALL: f32 = 14.0;
/// The blur is a mix of two curves. The share of the wider one is that of the veil times the first
/// number and less the second.
pub(crate) const WIDER: [f32; 2] = [1.12, 0.17];
/// From so far past the half of the veil on, in points, the content is as it is, and it is blurred
/// from so many points nearer on.
pub(crate) const CLEAR: [f32; 2] = [12.9, 2.7];

/// The share of a bell curve below `z` times its width, to 0.0002.
fn below(z: f32) -> f32 {
    1.0 / (1.0 + (-(0.07056 * z * z + 1.5976) * z).exp())
}

impl Veil {
    /// The veil of a bar `high` pixels high.
    pub(crate) const fn new(ground: Rgb, side: Side, hard: bool, high: f32, scale: f32) -> Self {
        Self {
            ground,
            share: if hard { 0.902 } else { 0.84 },
            side,
            hard,
            end: high,
            scale,
        }
    }

    /// A single colour over the bar and nothing beyond.
    pub(crate) const fn whole(self) -> Self {
        Self {
            share: 1.0,
            hard: true,
            ..self
        }
    }

    /// How far past the bar it goes, in pixels.
    pub(crate) fn tail(&self) -> f32 {
        if self.hard { 0.0 } else { TAIL * self.scale }
    }

    /// Where half of the veil is gone, in points before the end of the bar.
    pub(crate) const fn half(&self) -> f32 {
        match self.side {
            Side::Top => 8.0,
            Side::Bottom => 3.6,
        }
    }

    /// The standard deviations of the two curves that blur the content, in points.
    pub(crate) const fn blur(&self) -> [f32; 2] {
        if self.hard { [4.5; 2] } else { [0.625, 2.125] }
    }

    /// How many points above `y`, in pixels from the top of a piece `height` pixels high, the bar
    /// ends, and how much of the veil there is at that depth, from 0 to 1.
    fn depth(&self, y: f32, height: f32) -> (f32, f32) {
        let from = match self.side {
            Side::Top => y,
            Side::Bottom => height - y,
        };
        let before = (self.end - from) / self.scale;
        if self.hard {
            return (before, (before * self.scale + 0.5).clamp(0.0, 1.0));
        }
        (before, below((before - self.half()) / FALL))
    }

    /// How much of the content at `y` is not blurred at all, and how much by the wider curve.
    pub(crate) fn shares(&self, y: f32, height: f32) -> [f32; 2] {
        if self.hard {
            return [0.0; 2];
        }
        let (before, veil) = self.depth(y, height);
        let ([from, over], [times, less]) = (CLEAR, WIDER);
        let past = self.half() - before;
        let clear = ((past - from + over) / over).clamp(0.0, 1.0);
        [clear, (veil * times - less).clamp(0.0, 1.0) * (1.0 - clear)]
    }

    /// How much of row `y` is painted, and how much of that is the colour of the ground.
    pub(crate) fn row(&self, y: f32, height: f32) -> [f32; 2] {
        let (_, veil) = self.depth(y, height);
        if self.hard {
            [veil, self.share]
        } else {
            [1.0, veil * self.share]
        }
    }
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
    #[inline]
    pub fn on(self, el: El, around: Environment) -> El {
        if DRAWN && !around.reduce_transparency && !around.increase_contrast {
            let ground = [self.ground.r, self.ground.g, self.ground.b].map(encoded);
            let veil = Slot::Edge {
                ground,
                side: self.side,
                hard: self.hard,
            };
            return el
                .effect(MARK)
                .effect_data(veil.packed())
                .effect_bleed(if self.hard { NEAR } else { TAIL })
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

#[cfg(test)]
pub(crate) mod tests;
