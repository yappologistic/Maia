//! The outline of a piece of glass, and what the rim does with light, in pixels.

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_2_PI};

use crate::model::{Material, RIM, RIM_EDGE, RIM_FALL};

/// A corner that is smooth begins this many radii away from where its sides would meet.
const SMOOTH: f32 = 1.528_664_8;
/// The curve of a smooth corner as Rune draws it, by the angle seen from its centre.
const CURVE: [f32; 4] = [1.146_022_9, -0.375_731_6, 0.307_966_1, -0.077_243_54];

/// One corner: how round it is, and how much room it has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Corner {
    /// In pixels.
    pub radius: f32,
    /// Whether the curve begins gently, as `El::continuous_corners` has it.
    pub smooth: bool,
    /// Half of the shorter side of the piece.
    pub room: f32,
}

/// A point near the edge: how deep it lies, and which way is out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Near {
    pub depth: f32,
    /// Out across the upright side, and out across the level side.
    pub out: [f32; 2],
}

impl Corner {
    /// How far from the sides the corner reaches.
    pub(crate) fn reach(&self) -> f32 {
        let radius = self.radius.clamp(0.0, self.room);
        if self.smooth {
            (radius * SMOOTH).min(self.room)
        } else {
            radius
        }
    }

    /// The point `across` pixels from the upright side and `down` from the level one.
    pub(crate) fn near(&self, across: f32, down: f32) -> Near {
        let radius = self.radius.clamp(0.0, self.room);
        let straight = across.min(down);
        let round = |reach: f32| {
            let (x, y) = (reach - across, reach - down);
            (x > 0.0 && y > 0.0).then(|| (x, y, x.hypot(y)))
        };
        let circle = round(radius).map_or(straight, |(_, _, far)| radius - far);
        let depth = if self.smooth && radius > 0.0 {
            let reach = radius * SMOOTH;
            let smooth = round(reach).map_or(straight, |(x, y, far)| {
                let turn = y.atan2(x) * FRAC_2_PI * 2.0 - 1.0;
                let t = turn * turn;
                let curve = ((CURVE[3] * t + CURVE[2]) * t + CURVE[1]) * t + CURVE[0];
                reach * curve - far
            });
            // Where there is no room for the gentle beginning the corner is a plain arc
            let room = ((self.room / radius - 1.0) / (SMOOTH - 1.0)).clamp(0.0, 1.0);
            (smooth - circle) * room + circle
        } else {
            circle
        };
        let out = match round(self.reach()) {
            Some((x, y, far)) if far > 0.0 => [x / far, y / far],
            _ if across <= down => [1.0, 0.0],
            _ => [0.0, 1.0],
        };
        Near { depth, out }
    }
}

/// What the rim does at one depth: numbers of a material, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lens {
    pub depth: f32,
    pub reach: f32,
    pub scale: f32,
    pub light: f32,
    /// Whether light lies all around.
    pub around: bool,
}

impl Lens {
    pub(crate) fn of(material: &Material, scale: f32) -> Self {
        Self {
            depth: material.lens_depth * scale,
            reach: material.lens_reach * scale,
            scale,
            light: material.rim.share,
            around: material.rim.around,
        }
    }

    /// How many pixels further in the ground lies that is seen at `depth`.
    pub(crate) fn bend(&self, depth: f32) -> f32 {
        if self.depth <= 0.0 {
            return 0.0;
        }
        let t = (1.0 - depth / self.depth).clamp(0.0, 1.0);
        self.reach * (1.0 - (1.0 - t * t).max(0.0).sqrt())
    }

    /// How much light lies on a straight rim at `depth`, from 0 to 1.
    pub(crate) fn light(&self, depth: f32) -> f32 {
        let points = depth / self.scale;
        let inside = ((RIM - points) * self.scale + 0.5).clamp(0.0, 1.0);
        self.light * inside * (RIM_EDGE - RIM_FALL * points.max(0.0)).max(0.0)
    }

    /// How much of it there is where the rim faces `out`: in the corners that light falls on, and
    /// in the other two.
    pub(crate) fn facing(&self, [across, down]: [f32; 2]) -> [f32; 2] {
        if self.around {
            return [1.0; 2];
        }
        [across + down, across - down].map(|toward| {
            // All of it within 30 degrees of the light, and none 65 degrees away from it
            let t = (toward.abs() * FRAC_1_SQRT_2 - 0.38) * 2.0;
            let t = t.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        })
    }
}

/// The direction `out` turned towards the one from the middle of an oval, by `share`. `place` is
/// how far the point is from the middle on both axes, in parts of half the piece.
pub(crate) fn turned(out: [f32; 2], place: [f32; 2], share: f32) -> [f32; 2] {
    let ([x, y], [px, py]) = (out, place);
    let far = px.hypot(py);
    if share <= 0.0 || far <= 0.0 {
        return out;
    }
    let x = x * (1.0 - share) + px / far * share;
    let y = y * (1.0 - share) + py / far * share;
    let long = x.hypot(y);
    if long > 0.0 {
        [x / long, y / long]
    } else {
        out
    }
}

/// How much of a pixel `depth` from the edge is covered.
pub(crate) fn cover(depth: f32) -> f32 {
    (depth + 0.5).clamp(0.0, 1.0)
}
