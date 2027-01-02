//! The outline of a piece of glass, and what the rim does with light, in pixels.

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_2_PI};

use crate::model::{Material, Rim};

/// A corner that is smooth begins this many radii away from where its sides would meet.
const SMOOTH: f32 = 1.44;
/// The curve of a smooth corner by the angle seen from its centre, measured on macOS. It lies within
/// half a pixel of the one that Rune draws. The last is the first that is multiplied.
const CURVE: [f32; 6] = [
    1.127_416, -0.264_861, -0.172_465, 0.988_639, -1.069_646, 0.390_917,
];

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
        let side = if across <= down {
            [1.0, 0.0]
        } else {
            [0.0, 1.0]
        };
        let straight = Near {
            depth: across.min(down),
            out: side,
        };
        let round = |reach: f32| {
            let (x, y) = (reach - across, reach - down);
            let far = x.hypot(y);
            (x > 0.0 && y > 0.0 && far > 0.0).then(|| ([x / far, y / far], far))
        };
        let circle = round(radius).map_or(straight, |(out, far)| Near {
            depth: radius - far,
            out,
        });
        if !self.smooth || radius <= 0.0 {
            return circle;
        }
        let reach = radius * SMOOTH;
        let smooth = round(reach).map_or(straight, |([x, y], far)| {
            let turn = y.atan2(x) * FRAC_2_PI * 2.0 - 1.0;
            let t = turn * turn;
            let (mut curve, mut slope) = (0.0, 0.0);
            for part in CURVE.iter().rev() {
                slope = slope * t + curve;
                curve = curve * t + part;
            }
            // The curve does not run straight across the line from its centre
            let slope = slope * turn * (4.0 * FRAC_2_PI) / curve;
            let long = slope.hypot(1.0);
            Near {
                depth: (reach * curve - far) / long,
                out: [(x + slope * y) / long, (y - slope * x) / long],
            }
        });
        // Where there is no room for the gentle beginning the corner is a plain arc
        let room = ((self.room / radius - 1.0) / (SMOOTH - 1.0)).clamp(0.0, 1.0);
        let between = |one: f32, other: f32| one + (other - one) * room;
        let ([x, y], [smooth_x, smooth_y]) = (circle.out, smooth.out);
        let out = [between(x, smooth_x), between(y, smooth_y)];
        let long = out[0].hypot(out[1]).max(f32::MIN_POSITIVE);
        Near {
            depth: between(circle.depth, smooth.depth),
            out: out.map(|part| part / long),
        }
    }
}

/// What the rim does at one depth: numbers of a material, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lens {
    pub depth: f32,
    pub reach: f32,
    pub scale: f32,
    pub rim: Rim,
}

impl Lens {
    pub(crate) fn of(material: &Material, scale: f32) -> Self {
        Self {
            depth: material.lens_depth * scale,
            reach: material.lens_reach * scale,
            scale,
            rim: material.rim,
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
        let Rim {
            share,
            width,
            edge,
            fall,
            ..
        } = self.rim;
        let points = depth / self.scale;
        let before = (width - points) * self.scale;
        let mut inside = (before + 0.5).clamp(0.0, 1.0);
        if !self.rim.is_line() {
            // Light does not reach a pixel whose middle lies beyond its end
            inside *= (before * 8.0 + 0.5).clamp(0.0, 1.0);
        }
        share * inside * (edge - fall * points.max(0.0)).max(0.0)
    }

    /// How much of it there is where the rim faces `out`: in the corners that light falls on, and
    /// in the other two.
    pub(crate) fn facing(&self, [across, down]: [f32; 2]) -> [f32; 2] {
        // As much as falls on a surface that is turned away from the light
        [across + down, across - down].map(|toward| {
            let falls = toward.abs() * FACING;
            falls + (1.0 - falls) * self.rim.around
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

/// How much light a rim gets for each part of it that faces the light, which comes from a corner.
const FACING: f32 = 1.03 * FRAC_1_SQRT_2;

/// How much of a pixel is covered whose middle is `depth` from an edge that faces `out`. A pixel is
/// wider from corner to corner.
pub(crate) fn cover(depth: f32, [x, y]: [f32; 2]) -> f32 {
    let wide = (x.abs() + y.abs()).max(1.0);
    (depth / wide + 0.5).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// For any corner and any point near its edge: what is said to be out is out, and a step that
    /// way brings the point as much nearer to the edge.
    #[test]
    fn a_step_out_is_a_step_to_the_edge() {
        let mut seed = 89_u64;
        let mut roll = |most: f32| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 40) as f32 / (1_u32 << 24) as f32 * most
        };
        let mut looked = 0;
        for _ in 0..40_000 {
            let room = 10.0 + roll(300.0);
            let corner = Corner {
                radius: 2.0 + roll(room - 2.0),
                smooth: roll(1.0) < 0.5,
                room,
            };
            let (across, down) = (roll(room), roll(room));
            let Near { depth, out } = corner.near(across, down);
            let [x, y] = out;
            assert!((x.hypot(y) - 1.0).abs() < 1e-4, "{corner:?} {out:?}");
            // Further in than that the corner is not the same curve any more, and its light ends at
            // one point
            if !(0.5..4.0).contains(&depth) || depth > corner.radius / 4.0 {
                continue;
            }
            looked += 1;
            let closer = corner.near(across - x * 0.5, down - y * 0.5).depth;
            assert!(
                (depth - closer - 0.5).abs() < 0.02,
                "{corner:?} at {across} {down}: {depth} and then {closer}"
            );
            let whole = cover(depth, out);
            assert!(whole >= cover(closer, out) && whole <= 1.0);
        }
        assert!(looked > 300, "{looked}");
    }
}
