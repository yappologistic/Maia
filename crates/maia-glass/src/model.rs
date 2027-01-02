//! What glass is, in numbers. Both painters, the one for the graphics card and the one for the
//! processor, take them from here, and so does whoever asks which ink can be read on it.
//!
//! The numbers were measured on macOS 26: flat grounds in greys and colours for the tone, waves
//! of several lengths for the blur, and their phase for the way light is bent at the rim. Colours
//! are counted as the screen counts them, from 0 for none to 1 for all.

use std::ops::{Add, Mul, Sub};

use crate::glass::State;
use crate::scroll_edge::Veil;

/// A colour as the screen counts it, before it is cut to what a screen can show.
pub(crate) type Rgb = [f32; 3];

/// Everything that decides how one piece of glass looks, except its outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    pub kind: LookKind,
    pub state: State,
    pub dark: bool,
    /// Whether thin glass is dark. On macOS it turns with the ground, when that is darker than 0.2
    /// or brighter than 0.9 on average. Over the veil of a toolbar the ground never is.
    pub dusk: bool,
    /// Whether the window is the one being worked in.
    pub active: bool,
    /// Whether it is part of a toolbar, whose glass in a window behind is as bright as large glass.
    pub bar: bool,
    /// "Reduce transparency": of what is behind it only a tint is left.
    pub flat: bool,
    /// "Increase contrast": much less of what is behind it is seen, and there is a line around it.
    pub strong: bool,
    /// From 0, a solid colour, to 1, glass as macOS has it.
    pub strength: f32,
}

/// What the glass is made of, with its colour as the screen counts it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LookKind {
    Regular,
    Clear,
    /// Clear glass that is dark enough for white text.
    Dimmed,
    Tinted(Rgb),
}

/// How the ground behind glass becomes the colour of the glass.
///
/// With `l` the brightness of the ground, the glass is `level + slope l`, and what the ground
/// differs from grey is kept `chroma + chroma_slope l` times. Thick glass takes light from far
/// around as well, and thin glass follows a curve. In the end all of it is made fainter by `keep`,
/// and `add` is laid on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tone {
    pub level: Rgb,
    pub slope: Rgb,
    pub chroma: f32,
    pub chroma_slope: f32,
    /// What thin glass adds by the brightness of the ground.
    pub curve: Option<&'static Curve>,
    /// How thick the glass is, from 0 to 1.
    pub thick: f32,
    /// What thick glass takes from both grounds.
    pub deep: Deep,
    pub keep: f32,
    pub add: Rgb,
}

/// How thick glass takes light from the ground and from far around.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Deep {
    /// Through a second layer, as light glass does. See [`LIGHT_LAYERS`].
    Layered,
    /// As a sum of both, as in [`DARK_LAYERS`].
    Summed(&'static [[f32; 4]; 4]),
}

/// The brightness of glass, in 255ths, over 17 grounds from black to white.
pub(crate) type Curve = [f32; 17];

/// The light on the rim: a brighter and more colourful copy of the glass, laid over it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rim {
    pub level: f32,
    pub slope: f32,
    pub chroma: f32,
    /// How much of it there is, from 0 to 1.
    pub share: f32,
    /// How much of it lies all around, from 0 to 1. The rest falls from the top left and the bottom
    /// right.
    pub around: f32,
    /// How deep it goes, in points, the share of it at the edge itself, and how much of that is
    /// lost for each point further in.
    pub width: f32,
    pub edge: f32,
    pub fall: f32,
    /// How far beyond the edge it goes, in points.
    pub beyond: f32,
}

/// The blur. macOS blurs in steps that double, and mixes the two nearest: the ground itself, a
/// bell curve of `middle`, and one of `wide`, whose standard deviations are in points. How much
/// depends on how far from the edge the ground lies that is seen: half as much at the edge as in
/// the middle of the piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Blur {
    pub middle: f32,
    pub wide: f32,
    /// The share of the ground itself at the edge and in the middle.
    pub sharp: [f32; 2],
    /// The share of the wide curve, for `strength` times 1, a half at the edge and 1 in the
    /// middle. See [`Blur::shares`].
    pub strength: f32,
    /// How far the ground around the piece gives it its brightness, in points, or nothing.
    pub far: f32,
}

impl Blur {
    /// The shares of the ground itself and of the wide curve, where `inside` runs from 0 at the
    /// edge of the piece to 1 in its middle. What is left belongs to the middle curve.
    pub(crate) fn shares(&self, inside: f32) -> [f32; 2] {
        let inside = inside.clamp(0.0, 1.0);
        let [edge, middle] = self.sharp;
        let sharp = between(edge, middle, inside).clamp(0.0, 1.0);
        let sigma = self.strength * (0.5 + 0.5 * inside);
        let room = self.wide * self.wide - self.middle * self.middle;
        let wide = if room > 0.0 {
            (sigma * sigma - self.middle * self.middle) / room
        } else {
            0.0
        };
        [sharp, wide.clamp(0.0, 1.0 - sharp)]
    }
}

/// The numbers for one piece of glass of one size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Material {
    pub tone: Tone,
    pub rim: Rim,
    pub blur: Blur,
    /// How far from the edge light is bent, in points.
    pub lens_depth: f32,
    /// How far light is bent at the edge itself, in points.
    pub lens_reach: f32,
    /// How much the direction in which it is bent follows an oval in place of the outline.
    pub oval: f32,
    /// What a bar lays over the content that goes under it, instead of all the rest but the blur.
    pub veil: Option<Veil>,
}

impl Material {
    /// How many times smaller the picture for the narrower blur may be, as `cpu::soft::step_for`
    /// counts it: where light is bent a small picture shows, but not under a bar.
    pub(crate) const fn coarse(&self) -> f32 {
        if self.veil.is_some() { 2.0 } else { 0.8 }
    }

    /// One colour that nothing is seen through, with a grey line around it.
    pub(crate) fn plain([r, g, b, _]: [f32; 4], [line, _, _, share]: [f32; 4]) -> Self {
        Self {
            tone: Tone {
                level: [r, g, b],
                ..Tone::grey(0.0, 0.0, 0.0, 0.0)
            },
            rim: Rim {
                level: line,
                slope: 0.0,
                chroma: 0.0,
                share,
                around: 1.0,
                ..LIGHT_ON_RIM
            },
            blur: Blur {
                middle: 0.0,
                wide: 0.0,
                sharp: [0.0; 2],
                strength: 0.0,
                far: 0.0,
            },
            lens_depth: 0.0,
            lens_reach: 0.0,
            oval: 0.0,
            veil: None,
        }
    }
}

/// How much each colour adds to the brightness.
pub(crate) const WEIGHTS: Rgb = [0.2126, 0.7152, 0.0722];
/// Up to this height, in points, glass is as thin as a button or a bar.
pub(crate) const THIN: f32 = 64.0;
/// From this height on it is as thick as it gets.
const THICK: f32 = 160.0;
/// Up to the first height glass is lit from two corners, and from the second on all around.
const LARGE: [f32; 2] = [163.0, 213.0];
/// The light on the rim, without its colour.
const LIGHT_ON_RIM: Rim = Rim {
    level: 0.0,
    slope: 0.0,
    chroma: 0.0,
    share: 0.0,
    around: 0.0,
    width: 1.0,
    edge: 1.0,
    fall: 0.0,
    beyond: 0.0,
};

#[inline]
pub(crate) fn brightness(color: Rgb) -> f32 {
    luminance(color)
}

#[inline]
fn between(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share
}

impl Tone {
    pub(crate) const fn grey(level: f32, slope: f32, chroma: f32, chroma_slope: f32) -> Self {
        Self {
            level: [level; 3],
            slope: [slope; 3],
            chroma,
            chroma_slope,
            curve: None,
            thick: 0.0,
            deep: Deep::Layered,
            keep: 1.0,
            add: [0.0; 3],
        }
    }

    /// A tone whose brightness follows `curve`.
    const fn along(curve: &'static Curve, chroma: f32, chroma_slope: f32) -> Self {
        Self {
            curve: Some(curve),
            ..Self::grey(0.0, 0.0, chroma, chroma_slope)
        }
    }

    /// The same with a layer of `color` over it that hides `share` of it.
    fn under(self, color: Rgb, share: f32) -> Self {
        let layer = |add: f32, color: f32| between(add, color, share);
        let ([r, g, b], [to_r, to_g, to_b]) = (self.add, color);
        Self {
            keep: self.keep * (1.0 - share),
            add: [layer(r, to_r), layer(g, to_g), layer(b, to_b)],
            ..self
        }
    }

    /// The colour of the glass over `ground`, which may lie outside of what a screen can show.
    /// `far` is the ground far around.
    #[inline]
    pub(crate) fn over(&self, ground: Rgb, far: Rgb) -> Rgb {
        self.over_lit(ground, far, self.lit(ground))
    }

    /// What the curve of thin glass adds over `ground`.
    #[inline]
    pub(crate) fn lit(&self, ground: Rgb) -> f32 {
        self.curve
            .map_or(0.0, |curve| along(curve, brightness(ground)))
    }

    /// The same as [`Self::over`] where `base` is known already, from [`Self::lit`]. For one place,
    /// or for some at once.
    #[inline]
    pub(crate) fn over_lit<N: Number>(&self, ground: [N; 3], far: [N; 3], base: N) -> [N; 3] {
        let ([r, g, b], [level_r, level_g, level_b]) = (ground, self.level);
        let l = luminance(ground);
        let keep = N::of(self.chroma) + N::of(self.chroma_slope) * l;
        let one =
            |c: N, level: f32, slope: f32| N::of(level) + N::of(slope) * l + base + (c - l) * keep;
        let [slope_r, slope_g, slope_b] = self.slope;
        let near = [
            one(r, level_r, slope_r),
            one(g, level_g, slope_g),
            one(b, level_b, slope_b),
        ];
        let [r, g, b] = match self.deep {
            _ if self.thick <= 0.0 => near,
            Deep::Summed(table) => self.summed(table, near, ground, far),
            Deep::Layered => self.layered(near, ground, far),
        };
        let ([add_r, add_g, add_b], keep) = (self.add, N::of(self.keep));
        [
            r * keep + N::of(add_r),
            g * keep + N::of(add_g),
            b * keep + N::of(add_b),
        ]
    }

    /// The colour `near` of dark glass with what its thickness does to it. It takes the brightness
    /// and the colour from both grounds, and no limit to what a screen can show.
    #[inline]
    fn summed<N: Number>(
        &self,
        table: &[[f32; 4]; 4],
        near: [N; 3],
        ground: [N; 3],
        far: [N; 3],
    ) -> [N; 3] {
        let (here, there) = (luminance(ground), luminance(far));
        let ([r, g, b], [near_r, near_g, near_b], [far_r, far_g, far_b]) = (ground, near, far);
        let [level, squares, keep, keep_far] = *table;
        let [_, _, here_twice, there_twice] = squares.map(N::of);
        let level =
            sum(level, here, there) + here_twice * here * here + there_twice * there * there;
        let (keep, keep_far) = (sum(keep, here, there), sum(keep_far, here, there));
        let thick = N::of(self.thick);
        let one = |near: N, c: N, far: N| {
            let layer = level + (c - here) * keep + (far - there) * keep_far;
            near + (layer - near) * thick
        };
        [
            one(near_r, r, far_r),
            one(near_g, g, far_g),
            one(near_b, b, far_b),
        ]
    }

    /// The colour `near` of light glass with what its thickness does to it: a second, lighter layer
    /// under it that shows the ground far around. What of either no screen can show is cut off
    /// before they are mixed.
    #[inline]
    fn layered<N: Number>(&self, near: [N; 3], ground: [N; 3], far: [N; 3]) -> [N; 3] {
        let (here, there) = (luminance(ground), luminance(far));
        let ([near_r, near_g, near_b], [far_r, far_g, far_b]) = (near, far);
        let [share, level, keep, tops] = LIGHT_LAYERS;
        let [top, top_far, ..] = tops;
        let share = sum(share, here, there).within(0.0, 1.0) * N::of(self.thick);
        let (level, keep) = (sum(level, here, there), sum(keep, here, there));
        let one = |near: N, far: N| {
            let layer = (level + (far - there) * keep).within(0.0, top_far);
            let near = near.within(0.0, top);
            near + (layer - near) * share
        };
        [one(near_r, far_r), one(near_g, far_g), one(near_b, far_b)]
    }
}

/// What the colours of glass are counted in: one number, or the same number of some places.
pub(crate) trait Number:
    Copy + Add<Output = Self> + Sub<Output = Self> + Mul<Output = Self>
{
    /// This number, for each place.
    fn of(number: f32) -> Self;
    fn within(self, least: f32, most: f32) -> Self;
}

impl Number for f32 {
    #[inline]
    fn of(number: f32) -> Self {
        number
    }

    #[inline]
    fn within(self, least: f32, most: f32) -> Self {
        self.clamp(least, most)
    }
}

/// How bright a colour is.
#[inline]
fn luminance<N: Number>([r, g, b]: [N; 3]) -> N {
    let [of_r, of_g, of_b] = WEIGHTS.map(N::of);
    r * of_r + g * of_g + b * of_b
}

/// One line of the numbers of thick glass over two grounds of these brightnesses.
#[inline]
fn sum<N: Number>(line: [f32; 4], here: N, there: N) -> N {
    let [one, by_here, by_there, by_both] = line.map(N::of);
    one + by_here * here + (by_there + by_both * here) * there
}

/// What the thickest light glass is made of. Of each line the first number counts alone, the
/// second times the brightness of the ground, the third times that of the ground far around, and
/// the last times both: the share of the lower layer, its brightness and how much colour it keeps.
/// Then the brightest that the upper and the lower layer can be.
pub(crate) const LIGHT_LAYERS: [[f32; 4]; 4] = [
    [0.146, 0.217, -0.038, 0.349],
    [0.828, 0.0, 0.141, 0.0],
    [1.041, 0.0, 0.0, 0.0],
    [1.07, 1.66, 0.0, 0.0],
];
/// The same for dark glass: its brightness, what of it grows with the square of either brightness
/// (in the last two), and how much it keeps of the colour of the ground and of that far around.
pub(crate) static DARK_LAYERS: [[f32; 4]; 4] = [
    [0.059, 0.153, 0.246, -0.138],
    [0.0, 0.0, 0.076, -0.031],
    [0.346, -0.009, 0.157, 0.0],
    [0.417, -0.225, -0.064, 0.0],
];

/// The same for the glass of those who want less transparency, over the ground 40 points around.
static FLAT_LIGHT: [[f32; 4]; 4] = [
    [242.0 * B, 0.0, 0.0, 0.0],
    [0.0; 4],
    [0.0; 4],
    [0.165, 0.0, 0.0, 0.0],
];
/// The same in a window behind. In the dark no difference is known.
static FLAT_LIGHT_BEHIND: [[f32; 4]; 4] = [
    [250.0 * B, 0.0, 0.0, 0.0],
    [0.0; 4],
    [0.0; 4],
    [0.165, 0.0, 0.0, 0.0],
];
static FLAT_DARK: [[f32; 4]; 4] = [
    [20.0 * B, 0.0, 0.0, 0.0],
    [0.0; 4],
    [0.0; 4],
    [0.255, 0.0, 0.0, 0.0],
];
static FLAT_CLEAR_LIGHT: [[f32; 4]; 4] = [
    [0.27, 0.0, 0.49, 0.0],
    [0.0; 4],
    [0.0; 4],
    [0.5, 0.0, 0.0, 0.0],
];
static FLAT_CLEAR_DARK: [[f32; 4]; 4] = [
    [0.05, 0.0, 0.43, 0.0],
    [0.0; 4],
    [0.0; 4],
    [0.45, 0.0, 0.0, 0.0],
];
/// How far around that is, in points.
const FLAT_FAR: f32 = 40.0;
/// And for the thickest glass of those who want more contrast.
static STRONG_LIGHT: [[f32; 4]; 4] = [
    [0.898, 0.0, 0.069, 0.0],
    [0.0; 4],
    [0.03, 0.0, 0.0, 0.0],
    [0.345, 0.0, 0.0, 0.0],
];
static STRONG_DARK: [[f32; 4]; 4] = [
    [0.04, 0.0, 0.237, 0.0],
    [0.0; 4],
    [0.12, 0.0, 0.0, 0.0],
    [0.49, 0.0, 0.0, 0.0],
];

/// The value of `curve` over a ground of the brightness `l`.
#[inline]
fn along(curve: &Curve, l: f32) -> f32 {
    let at = (l * 16.0).clamp(0.0, 16.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is between 0 and 16"
    )]
    let first = at as usize;
    let value = |i: usize| curve.get(i.min(16)).copied().unwrap_or_default();
    between(value(first), value(first + 1), at.fract()) * B
}

impl Rim {
    /// Whether it is a line, which lies partly beyond the edge, and no light.
    pub(crate) fn is_line(&self) -> bool {
        self.beyond > 0.0
    }

    /// The colour of the light over glass of the colour `glass`.
    pub(crate) fn over(&self, glass: Rgb) -> Rgb {
        let l = brightness(glass);
        let base = self.level + self.slope * l;
        glass.map(|c| (base + (c - l) * self.chroma).min(1.0))
    }
}

/// From bytes to what the rest counts in.
const B: f32 = 1.0 / 255.0;

impl Look {
    /// The numbers for a piece whose shorter side is `short` points.
    pub(crate) fn material(&self, short: f32) -> Material {
        let short = if short.is_finite() {
            short.max(0.0)
        } else {
            THICK
        };
        let thin = short <= THIN;
        // How far the piece is on the way to the thickest glass
        let thick = ((short - THIN) / (THICK - THIN)).clamp(0.0, 1.0);
        let clear = matches!(self.kind, LookKind::Clear | LookKind::Dimmed);
        let glass = match (thin && self.active, self.dusk) {
            (true, false) if clear => Tone::along(&LIGHT, 0.27, 0.45),
            (true, true) if clear => Tone::along(&CLEAR_DARK, 0.705, -0.27),
            (true, false) => Tone::grey(220.0 * B, 33.0 * B, 0.28, 0.41),
            (true, true) => Tone::grey(19.0 * B, 65.0 * B, 0.70, -0.25),
            _ => self.regular(thin && !self.bar, thick),
        };
        let glass = match (self.flat, self.strong) {
            (true, _) => self.faint(clear),
            (false, true) if !clear => self.contrasted(thin, thick),
            (false, _) => glass,
        };
        let tone = match self.kind {
            LookKind::Regular => glass,
            LookKind::Clear if thin => glass,
            LookKind::Dimmed if thin => glass.under([0.0; 3], CLEAR_DIM),
            LookKind::Clear if self.flat => glass,
            LookKind::Dimmed if self.flat => glass.under([0.0; 3], CLEAR_DIM),
            LookKind::Clear => CLEAR,
            LookKind::Dimmed => CLEAR.under([0.0; 3], CLEAR_DIM),
            LookKind::Tinted(color) => self.tinted(color, thin, thick),
        };
        let ground = if self.dark { 20.0 * B } else { 242.0 * B };
        let solid = match self.kind {
            LookKind::Tinted(color) => color,
            LookKind::Regular | LookKind::Clear | LookKind::Dimmed => [ground; 3],
        };
        // Less transparency has a look of its own, whatever a program does to the rest
        let strength = if self.strength.is_finite() && !self.flat {
            self.strength.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let tone = self.touched(tone.under(solid, 1.0 - strength));
        let lens = match (self.kind, thin) {
            (LookKind::Clear | LookKind::Dimmed, true) => {
                (short * 0.42).min(LENS_DEPTH).min(short * 0.5)
            }
            (_, true) => short * 0.25,
            _ => LENS_DEPTH,
        };
        let reach = match (self.kind, thin) {
            (LookKind::Clear | LookKind::Dimmed, true) => short.min(LENS_REACH),
            (_, true) => short * 0.8,
            _ => LENS_REACH,
        };
        let blur = self.blur(short, thin, thick);
        Material {
            tone,
            rim: self.rim(short),
            blur: Blur {
                far: if self.flat { FLAT_FAR } else { blur.far },
                ..blur
            },
            lens_depth: lens,
            lens_reach: reach,
            oval: match self.kind {
                LookKind::Regular | LookKind::Tinted(_) if !thin => OVAL,
                _ => 0.0,
            },
            veil: None,
        }
    }

    /// The tone of regular glass.
    fn regular(&self, thin: bool, thick: f32) -> Tone {
        match (self.dark, self.active, thin) {
            (false, _, true) => Tone::grey(217.0 * B, 32.0 * B, 0.28, 0.41),
            (true, _, true) => Tone::grey(19.0 * B, 77.0 * B, 0.70, -0.25),
            (false, false, false) => Tone::grey(172.0 * B, 75.0 * B, 0.61, 0.10),
            (true, false, false) => Tone::grey(33.0 * B, 66.0 * B, 0.63, -0.05),
            (false, true, false) => Tone {
                thick,
                ..Tone::grey(
                    0.681 - 0.0015 * (1.0 - thick),
                    0.3185 - 0.006 * (1.0 - thick),
                    0.60,
                    0.0,
                )
            },
            (true, true, false) => Tone {
                thick,
                deep: Deep::Summed(&DARK_LAYERS),
                ..Tone::grey(0.1177, 0.225, 0.60, 0.0)
            },
        }
    }

    /// The tone where less transparency is wanted: one brightness, whatever lies behind, and a tint
    /// of the colours far around.
    fn faint(&self, clear: bool) -> Tone {
        let table = match (clear, self.dark) {
            (false, false) if !self.active => &FLAT_LIGHT_BEHIND,
            (false, false) => &FLAT_LIGHT,
            (false, true) => &FLAT_DARK,
            (true, false) => &FLAT_CLEAR_LIGHT,
            (true, true) => &FLAT_CLEAR_DARK,
        };
        Tone {
            thick: 1.0,
            deep: Deep::Summed(table),
            ..Tone::grey(0.0, 0.0, 0.0, 0.0)
        }
    }

    /// The tone of regular glass where more contrast is wanted.
    fn contrasted(&self, thin: bool, thick: f32) -> Tone {
        let (tone, table) = if self.dark {
            (Tone::grey(20.8 * B, 4.8 * B, 0.25, 0.035), &STRONG_DARK)
        } else {
            (Tone::grey(234.5 * B, 13.3 * B, 0.135, 0.03), &STRONG_LIGHT)
        };
        Tone {
            thick: if thin { 0.0 } else { thick },
            deep: Deep::Summed(table),
            ..tone
        }
    }

    /// The tone of glass in `color`, which hides almost all of what is behind it: light glass is
    /// darker than its colour over a dark ground and reaches it over a light one, and dark glass
    /// gets lighter than it.
    fn tinted(&self, color: Rgb, thin: bool, thick: f32) -> Tone {
        let [red, _, blue] = color;
        let (level, slope) = if self.dark {
            let lifted = |c: f32| c + 0.043 * red * (1.0 - c);
            let slope = 0.043 * (1.0 + 0.5 * red);
            (color.map(lifted), color.map(|c| slope * (1.0 - c)))
        } else {
            let share = if thin {
                0.62
            } else {
                between(1.0, 0.87, thick)
            };
            let l = brightness(color);
            // What is blue loses more of it
            let more = 0.094 * (blue - red).max(0.0);
            let lost = |c: f32| (18.0 * B + more * (c - l)) * share;
            (color.map(|c| c - lost(c)), color.map(|c| lost(c) - B))
        };
        Tone {
            level,
            slope,
            ..Tone::grey(0.0, 0.0, 0.0, 0.0)
        }
    }

    /// How a piece `short` points high blurs what is behind it.
    fn blur(&self, short: f32, thin: bool, thick: f32) -> Blur {
        let clear = matches!(self.kind, LookKind::Clear | LookKind::Dimmed);
        if clear {
            return Blur {
                middle: 2.05,
                wide: 2.05,
                sharp: [0.4, 0.1],
                strength: 0.0,
                far: 0.0,
            };
        }
        // What macOS calls the radius of the blur
        let radius = (4.0 / 3.0 + (short - 48.0) / 42.0).clamp(4.0 / 3.0, 4.0);
        if thin {
            let sharp = |radius: f32| 0.59 - 0.16 * (radius - 1.1);
            return Blur {
                middle: 6.2,
                wide: 6.2,
                sharp: [sharp(radius / 2.0), sharp(radius)],
                strength: 0.0,
                far: 0.0,
            };
        }
        let sharp = |radius: f32| 0.23 * (2.5 - radius);
        Blur {
            middle: 4.3,
            wide: 8.9,
            sharp: [sharp(radius / 2.0), sharp(radius)],
            strength: 1.78 * radius,
            far: if thick > 0.0 {
                0.93 * (0.7 * short).min(160.0)
            } else {
                0.0
            },
        }
    }

    /// Dark glass that is held gets lighter, and light glass gets darker.
    fn touched(&self, tone: Tone) -> Tone {
        let share = match self.state {
            State::Rest => return tone,
            State::Hovered => HOVERED,
            State::Pressed => 1.0,
        };
        if self.dark {
            tone.under([1.0; 3], 0.08 * share)
        } else {
            Tone {
                add: tone.add.map(|c| c - 20.0 * B * share),
                ..tone
            }
        }
    }

    fn rim(&self, short: f32) -> Rim {
        if self.strong {
            // A line of one point, a quarter of which lies beyond the edge
            return Rim {
                level: if self.dark { 1.0 } else { 0.0 },
                share: if self.dark { 0.9 } else { 0.95 },
                around: 1.0,
                width: 0.75,
                edge: 1.0,
                fall: 0.0,
                beyond: 0.25,
                ..LIGHT_ON_RIM
            };
        }
        // All kinds of glass have the same light: what lies there gets closer to white in the light,
        // and brighter as it is in the dark
        let small = short <= THIN && self.active;
        let dark = if small { self.dusk } else { self.dark };
        let (level, slope, chroma, edge, fall) = if dark {
            (38.5, 1.365, 3.03, 1.0, 0.727)
        } else {
            (211.5, 0.192, 1.506, 1.06, 0.769)
        };
        Rim {
            level: level * B,
            slope,
            chroma,
            share: if self.active { 1.0 } else { 0.0 },
            around: ((short - LARGE[0]) / (LARGE[1] - LARGE[0])).clamp(0.0, 1.0),
            edge,
            fall,
            ..LIGHT_ON_RIM
        }
    }
}

/// How much of the ground around a piece takes part in its blur, in points.
pub(crate) const AROUND_THIN: f32 = 13.0;
pub(crate) const AROUND_THICK: f32 = 96.0;

/// How far from the edge thick glass bends light, in points.
pub(crate) const LENS_DEPTH: f32 = 20.0;
/// How far it bends light at the edge.
pub(crate) const LENS_REACH: f32 = 60.0;
/// Clear glass that is not thin.
const CLEAR: Tone = Tone::grey(18.67 * B, 1.042, 1.03, 0.0);
/// How much thick glass bends light towards the middle of an oval.
const OVAL: f32 = 0.5;
/// The same for the light on the rim.
pub(crate) const RIM_OVAL: f32 = 0.42;
/// The part of being held that glass shows when a pointer is over it.
const HOVERED: f32 = 0.4;
/// How much black goes over clear glass that has text on it.
const CLEAR_DIM: f32 = 0.55;
/// Thin glass while it is light.
static LIGHT: Curve = [
    143.0, 151.0, 158.9, 166.9, 172.9, 181.8, 187.9, 194.8, 203.8, 214.3, 223.1, 229.1, 235.1,
    241.1, 246.0, 250.0, 253.0,
];
/// Thin clear glass while it is dark.
static CLEAR_DARK: Curve = [
    81.0, 90.0, 103.9, 112.0, 124.8, 144.6, 163.5, 180.6, 193.7, 205.2, 214.1, 222.0, 226.1, 229.0,
    232.0, 235.5, 239.0,
];
