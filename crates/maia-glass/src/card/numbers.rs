//! What the programs on the card are told, in the order in which they read it.

use rune::render::EffectSite;

use crate::cpu::Piece;
use crate::model::{Curve, Deep, LIGHT_LAYERS, RIM_OVAL, Tone};
use crate::paint::Placed;
use crate::scroll_edge::{CLEAR, FALL, Side, WIDER};

/// How many numbers a piece has.
pub(super) const PIECE: usize = 124;
/// How many numbers one of the blurring steps has.
pub(super) const STEP: usize = 16;

/// Numbers one after the other, as the card reads them.
pub(super) struct Numbers<const N: usize> {
    all: [f32; N],
    used: usize,
}

impl<const N: usize> Numbers<N> {
    pub(super) const fn new() -> Self {
        Self {
            all: [0.0; N],
            used: 0,
        }
    }

    pub(super) fn put(&mut self, numbers: &[f32]) {
        let room = self.all.iter_mut().skip(self.used);
        for (to, from) in room.zip(numbers) {
            *to = *from;
        }
        self.used += numbers.len();
    }

    pub(super) fn bytes(&self) -> impl Iterator<Item = u8> {
        self.all.iter().flat_map(|number| number.to_ne_bytes())
    }

    /// Whether as many were put in as the program reads.
    #[cfg(test)]
    pub(super) fn is_full(&self) -> bool {
        self.used == N
    }
}

/// Where a piece lies and what of the ground is known there, in pixels of the picture drawn to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub at: [f32; 2],
    /// Two corners of the ground that can be looked at.
    pub known: [f32; 4],
    pub opacity: f32,
    pub behind: f32,
    /// Whether the picture drawn to counts light and not what the screen shows.
    pub linear_light: bool,
    pub clip: [f32; 4],
    pub fade: [u32; 4],
    pub origin: [f32; 2],
    pub target: [f32; 2],
}

impl Place {
    /// Where the piece at `site` lies.
    #[expect(clippy::cast_precision_loss, reason = "a window is not that large")]
    pub(super) fn of(site: &EffectSite<'_>, placed: &Placed) -> Self {
        let [left, top, width, height] = site.scissor.map(|side| side as f32);
        Self {
            at: placed.at.map(|at| at as f32),
            known: [left, top, left + width, top + height],
            opacity: site.opacity.clamp(0.0, 1.0),
            behind: placed.behind,
            linear_light: site.format.is_srgb() || !site.srgb_blend,
            clip: site.instance.clip,
            fade: site.instance.fade,
            origin: site.origin,
            target: site.size.map(|side| side as f32),
        }
    }
}

/// The small pictures of the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Small {
    /// Pixels to a cell.
    pub step: f32,
    /// Where the first cell begins.
    pub grid: [f32; 2],
    pub size: [f32; 2],
    /// Cells of the small picture to a cell of the one of what is far around, or nothing.
    pub far_step: f32,
    /// How many cells that one has beyond each side.
    pub beyond: f32,
    pub far_size: [f32; 2],
}

impl Small {
    /// Where nothing is looked through.
    pub(super) const NONE: Self = Self {
        step: 1.0,
        grid: [0.0; 2],
        size: [1.0; 2],
        far_step: 0.0,
        beyond: 0.0,
        far_size: [1.0; 2],
    };
}

const fn flag(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

fn curve(tone: &Tone) -> [f32; 20] {
    let mut all = [0.0; 20];
    let none: Curve = [0.0; 17];
    let curve = tone.curve.unwrap_or(&none);
    for (to, from) in all.iter_mut().zip(curve) {
        *to = from / 255.0;
    }
    all
}

/// Everything about a piece, as `Piece` in `glass.wgsl` has it.
pub(super) fn of_piece(piece: &Piece, place: &Place, small: &Small) -> Numbers<PIECE> {
    let Piece {
        width,
        height,
        radii,
        smooth,
        grown,
        scale,
        material,
    } = *piece;
    let (tone, rim, blur) = (&material.tone, &material.rim, &material.blur);
    #[expect(clippy::cast_precision_loss, reason = "a window is not that large")]
    let size = [width as f32, height as f32];
    let [sharp_edge, sharp_middle] = blur.sharp;
    let mut numbers = Numbers::new();
    numbers.put(&place.at);
    numbers.put(&size);
    numbers.put(&radii);
    numbers.put(&[
        scale,
        flag(smooth),
        place.opacity,
        flag(place.linear_light),
        material.lens_depth * scale,
        material.lens_reach * scale,
        material.oval,
        if material.oval > 0.0 { RIM_OVAL } else { 0.0 },
        rim.level,
        rim.slope,
        rim.chroma,
        rim.share,
        flag(rim.around),
        rim.width,
        rim.edge,
        rim.fall,
    ]);
    numbers.put(&tone.level);
    numbers.put(&[tone.chroma]);
    numbers.put(&tone.slope);
    numbers.put(&[tone.chroma_slope]);
    numbers.put(&tone.add);
    numbers.put(&[
        tone.keep,
        tone.thick,
        flag(matches!(tone.deep, Deep::Summed(_))),
        flag(tone.curve.is_some()),
        // Where the processor looks at a ground half as large, the card takes a softer look
        flag(!(blur.far > 0.0 && scale >= 1.5)),
        sharp_edge,
        sharp_middle,
        blur.strength,
        small.far_step,
        blur.middle,
        blur.wide,
        place.behind,
        small.step,
    ]);
    numbers.put(&small.grid);
    numbers.put(&small.size);
    numbers.put(&place.known);
    numbers.put(&small.far_size);
    numbers.put(&[small.far_step.max(1.0), small.beyond]);
    numbers.put(&curve(tone));
    let layers = match tone.deep {
        Deep::Summed(table) => table,
        Deep::Layered => &LIGHT_LAYERS,
    };
    for line in layers {
        numbers.put(line);
    }
    let (ground, others) = material.veil.map_or_else(Default::default, |veil| {
        let ([from, over], [times, less]) = (CLEAR, WIDER);
        let kind = if veil.hard { 1.0 } else { 2.0 };
        let foot = flag(veil.side == Side::Bottom);
        let others = [
            kind,
            foot,
            veil.end,
            veil.share,
            veil.half(),
            FALL,
            from,
            over,
            times,
            less,
        ];
        (veil.ground, others)
    });
    numbers.put(&ground);
    numbers.put(&others);
    numbers.put(&[grown, rim.beyond * scale, 0.0]);
    numbers.put(&place.clip);
    numbers.put(&place.fade.map(f32::from_bits));
    numbers.put(&place.origin);
    numbers.put(&place.target);
    numbers
}
