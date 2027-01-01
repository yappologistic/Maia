//! Glass painted by the processor.
//!
//! The ground is blurred in a small picture, which already has the colours of glass. Every pixel
//! of the piece then takes one look at it: those in the middle where they are, and those near the
//! rim further in, as the rim bends light. Where that is and how the light falls is kept in a
//! table from one frame to the next.

mod rows;
pub(crate) mod soft;

use crate::model::{Material, RIM_OVAL, Rim};
use crate::outline::{Corner, Lens, cover, turned};
pub(crate) use soft::Ground;
use soft::{Fine, Soft, Through, line, one};

/// A piece of glass in whole pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Piece {
    pub width: usize,
    pub height: usize,
    /// Radii in pixels: top left, top right, bottom right, bottom left.
    pub radii: [f32; 4],
    pub smooth: bool,
    /// How many pixels at each side are there for a line beyond the edge, which lies inside them.
    pub grown: f32,
    /// Pixels to a point.
    pub scale: f32,
    pub material: Material,
}

/// A painted pixel: blue, green, red, and how much of the pixel is glass.
pub(crate) type Px = [u8; 4];

/// What is known of a pixel near the rim without knowing the ground.
#[derive(Clone, Copy, Default)]
struct Spot {
    /// How far in the ground lies that is seen, in 32nds of a pixel.
    bend: [i16; 2],
    /// The light on it where light falls, and where it passes by.
    light: [u8; 2],
    /// How much of it is glass.
    cover: u8,
}

/// The size of the small picture, which the looks of the columns depend on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Small {
    step: usize,
    width: usize,
    /// Where the piece begins in it, in pixels.
    from: i32,
}

/// The parts of a piece that do not depend on the ground.
#[derive(Default)]
struct Shape {
    of: Option<(Piece, Small)>,
    /// Half of the piece, in whole pixels.
    half: [usize; 2],
    /// How many rows from the top, and columns from the side, the rim takes.
    band: usize,
    /// The rim of one quarter of the piece, or of all four where the corners differ: the whole
    /// row above `band`, and as many pixels as that below.
    spots: Vec<Spot>,
    used: u64,
}

/// Between which two pixels of the small picture to look, and how near to the second, in 256ths.
#[derive(Clone, Copy, Default)]
struct Look {
    first: u16,
    second: u16,
    share: u16,
}

/// A row of pixels that is made of cells twice as large, and what it is made in.
#[derive(Default)]
struct Doubled {
    mixed: Vec<u16>,
    /// The left and the right pixel of each cell.
    halves: [Vec<Px>; 2],
    pixels: Vec<Px>,
}

/// A painted row of a piece.
pub(crate) struct Row<'a> {
    pub pixels: &'a [Px],
    /// The light, in 255ths, that lies over each pixel and the ground beside the glass. It is laid
    /// on by [`lit`] once the two are mixed. Pixels that are all glass have it already.
    pub beside: &'a [u8],
}

/// Paints pieces of glass and keeps what the next frame can use again.
#[derive(Default)]
pub(crate) struct Painter {
    soft: Soft,
    shapes: Vec<Shape>,
    row: Doubled,
    line: Vec<Px>,
    beside: Vec<u8>,
    clock: u64,
}

/// More shapes than this are never on one window's glass at the same time.
const SHAPES: usize = 24;
/// 32nds of a pixel, in which the way light is bent is kept.
const PARTS: f32 = 32.0;

#[expect(clippy::cast_precision_loss, reason = "a window is not that large")]
fn px(count: usize) -> f32 {
    count as f32
}

impl Look {
    /// The same for the middle of pixel `at`, or as many 32nds of a pixel from there as light is
    /// `bent`. Whole numbers do, as `step` is 1 or 2.
    #[inline]
    fn bent(at: i32, bent: i16, step: usize, count: usize) -> Self {
        let last = whole(count.saturating_sub(1)) * 256;
        let place = at * 256 + 128 + i32::from(bent) * 8;
        let cell = (if step == 2 { place >> 1 } else { place } - 128).clamp(0, last);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it lies between nothing and the last cell"
        )]
        let (first, share) = ((cell >> 8) as u16, (cell & 255) as u16);
        Self {
            first,
            second: if cell >= last { first } else { first + 1 },
            share,
        }
    }

    /// At `place` pixels, in a small picture of `count` cells that stand for `step` pixels each.
    fn at(place: f32, step: usize, count: usize) -> Self {
        let last = count.saturating_sub(1);
        let cell = (place / px(step) - 0.5).clamp(0.0, px(last));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it lies between nothing and the last cell"
        )]
        let (first, share) = (cell as usize, (cell.fract() * 256.0) as u16);
        let short = |i: usize| u16::try_from(i.min(last)).unwrap_or(u16::MAX);
        Self {
            first: short(first),
            second: short(first + 1),
            share,
        }
    }
}

impl Shape {
    fn new(piece: Piece, small: Small) -> Self {
        let half @ [half_width, half_height] = [piece.width.div_ceil(2), piece.height.div_ceil(2)];
        let lens = Lens::of(&piece.material, piece.scale);
        let corner = |radius: f32| Corner {
            radius,
            smooth: piece.smooth,
            room: px(piece.width.min(piece.height)) / 2.0,
        };
        let reach = piece
            .radii
            .iter()
            .map(|radius| corner(*radius).reach())
            .fold(lens.depth, f32::max)
            + piece.grown;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is no more than the room of the piece"
        )]
        let band = reach.clamp(1.0, 16384.0).ceil() as usize;
        let same = piece.radii.windows(2).all(|two| two.first() == two.last());
        let kinds = if same { 1 } else { 4 };
        let mut shape = Self {
            of: Some((piece, small)),
            half,
            band: band.min(half_width),
            spots: Vec::new(),
            used: 0,
        };
        shape.spots.reserve_exact(shape.start(half_height) * kinds);
        let middle = [px(piece.width) / 2.0, px(piece.height) / 2.0];
        for radius in piece.radii.iter().take(kinds) {
            let corner = corner(*radius);
            for y in 0..half_height {
                for x in 0..shape.wide(y) {
                    let at = [px(x) + 0.5, px(y) + 0.5];
                    shape.spots.push(spot(&corner, &lens, &piece, at, middle));
                }
            }
        }
        shape
    }

    /// How many pixels of row `y` the table knows.
    fn wide(&self, y: usize) -> usize {
        let [width, _] = self.half;
        if y < self.band { width } else { self.band }
    }

    /// How many it knows of all rows above `y`.
    fn start(&self, y: usize) -> usize {
        let [width, _] = self.half;
        y.min(self.band) * width + y.saturating_sub(self.band) * self.band
    }

    fn bytes(&self) -> usize {
        self.spots.capacity() * size_of::<Spot>()
    }

    /// What is known of row `y` as seen from corner `corner`.
    fn spots(&self, corner: usize, y: usize) -> &[Spot] {
        let [_, height] = self.half;
        let quarter = self.start(height);
        let before = if self.spots.len() > quarter {
            corner * quarter
        } else {
            0
        };
        let from = before + self.start(y);
        self.spots
            .get(from..from + self.wide(y))
            .unwrap_or_default()
    }
}

#[expect(clippy::cast_precision_loss, reason = "a window is not that large")]
fn offset(pixels: i32) -> f32 {
    pixels as f32
}

/// A share from 0 to 1 as a byte.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is brought into the range first"
)]
fn byte(share: f32) -> u8 {
    (share.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn spot(corner: &Corner, lens: &Lens, piece: &Piece, at: [f32; 2], middle: [f32; 2]) -> Spot {
    let ([across, down], [half_width, half_height]) = (at, middle);
    let near = corner.near(across, down);
    let depth = near.depth - piece.grown;
    let bend = lens.bend(depth.max(0.0));
    let reached = cover(depth + piece.material.rim.beyond * piece.scale, near.out);
    let light = lens.light(depth);
    let place = [
        (1.0 - across / half_width).max(0.0),
        (1.0 - down / half_height).max(0.0),
    ];
    let oval = piece.material.oval;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "it is brought into the range first"
    )]
    let part = |out: f32| (out * bend * PARTS).clamp(-32000.0, 32000.0) as i16;
    let light_oval = if oval > 0.0 { RIM_OVAL } else { 0.0 };
    let facing = lens.facing(turned(near.out, place, light_oval));
    Spot {
        bend: turned(near.out, place, oval).map(part),
        light: facing.map(|facing| byte((light * facing).min(1.0) * reached)),
        cover: byte(cover(depth, near.out)),
    }
}

impl Painter {
    /// Gets ready to paint `piece` over `ground`. Returns what
    /// [`Self::line`] needs to know, or `None` where there is nothing to paint.
    pub(crate) fn begin(&mut self, piece: Piece, ground: Ground<'_>, behind: f32) -> Option<usize> {
        if piece.width == 0
            || piece.height == 0
            || piece.width > 32768
            || piece.height > 32768
            || ground.width == 0
            || ground.height == 0
        {
            return None;
        }
        let through = Through {
            size: [px(piece.width), px(piece.height)],
            radius: piece.radii.iter().copied().fold(0.0, f32::max),
            scale: piece.scale,
        };
        self.soft.look(ground, through, &piece.material, behind);
        self.clock += 1;
        let small = Small {
            step: self.soft.step,
            width: self.soft.width,
            from: self.soft.at[0],
        };
        let of = Some((piece, small));
        let found = self.shapes.iter().position(|shape| shape.of == of);
        let index = if let Some(found) = found {
            found
        } else {
            if self.shapes.len() >= SHAPES {
                let ages = self.shapes.iter().enumerate();
                let (oldest, _) = ages.min_by_key(|(_, shape)| shape.used)?;
                self.shapes.swap_remove(oldest);
            }
            self.shapes.push(Shape::new(piece, small));
            self.shapes.len() - 1
        };
        self.shapes.get_mut(index)?.used = self.clock;
        Some(index)
    }

    /// Paints row `y` of the piece that was begun last.
    pub(crate) fn line(&mut self, shape: usize, y: usize) -> Row<'_> {
        self.line.clear();
        self.beside.clear();
        let nothing = Row {
            pixels: &[],
            beside: &[],
        };
        let Some(shape) = self.shapes.get(shape) else {
            return nothing;
        };
        let Some((piece, small)) = shape.of else {
            return nothing;
        };
        self.beside.resize(piece.width, 0);
        let from_top = y * 2 < piece.height;
        let down = if from_top { y } else { piece.height - 1 - y };
        let soft = &self.soft;
        let middle = soft.down(y);
        let above = line(&soft.cells, middle.first.into(), soft.width);
        let below = line(&soft.cells, middle.second.into(), soft.width);
        let from = usize::try_from(small.from).unwrap_or_default();
        if small.from >= 0 && small.step == 2 {
            doubled(above, below, middle.share, &mut self.row);
            let halves = self.row.pixels.get(from / 2 * 2..).unwrap_or_default();
            let seen = piece.width.min(halves.len());
            self.line
                .extend_from_slice(halves.get(..seen).unwrap_or_default());
        } else if small.from >= 0 && small.step == 1 && middle.share == 0 {
            let all = above.get(from..).unwrap_or_default();
            self.line.resize(piece.width.min(all.len()), [0; 4]);
            let to = self.line.as_flattened_mut().iter_mut();
            for (to, c) in to.zip(all.as_flattened()) {
                *to = shown(*c);
            }
        }
        // What lies beyond the window is like its last column
        for x in self.line.len()..piece.width {
            self.line
                .push(soft.cell(&soft.pair(whole(y), 0), whole(x), 0).map(shown));
        }
        let rim = &piece.material.rim;
        // Most of a row sees the same rows of the small picture, so these are looked up only once
        let mut seen = (0, soft.pair(whole(y), 0));
        let mut paint = |pixel: &mut Px, beside: &mut u8, x: usize, spot: &Spot, left: bool| {
            let [across, down] = spot.bend;
            let across = if left { across } else { -across };
            let down = if from_top { down } else { -down };
            if (across, down) != (0, 0) {
                if seen.0 != down {
                    seen = (down, soft.pair(whole(y), down));
                }
                *pixel = soft.cell(&seen.1, whole(x), across).map(shown);
            }
            let [falls, passes] = spot.light;
            let light = if left == from_top { falls } else { passes };
            if spot.cover == u8::MAX {
                lit(pixel, rim, light);
            } else {
                *beside = light;
            }
            let [.., cover] = pixel;
            *cover = spot.cover;
        };
        let (left, right) = if from_top { (0, 1) } else { (3, 2) };
        let spots = shape.spots(left, down).iter();
        let row = self.line.iter_mut().zip(&mut self.beside).enumerate();
        for ((x, (pixel, beside)), spot) in row.zip(spots) {
            paint(pixel, beside, x, spot, true);
        }
        let spots = shape.spots(right, down).iter();
        let row = self.line.iter_mut().zip(&mut self.beside).enumerate();
        for ((x, (pixel, beside)), spot) in row.rev().zip(spots) {
            paint(pixel, beside, x, spot, false);
        }
        if let Some(veil) = &piece.material.veil {
            let [cover, share] = veil.row(px(y) + 0.5, px(piece.height));
            let [r, g, b] = veil.ground.map(|c| c * 255.0 * share + 0.5);
            let cover = byte(cover);
            for pixel in &mut self.line {
                let [blue, green, red, _] = pixel.map(|c| f32::from(c) * (1.0 - share));
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "it lies between two bytes"
                )]
                let shown = [blue + b, green + g, red + r].map(|c| c as u8);
                let [blue, green, red] = shown;
                *pixel = [blue, green, red, cover];
            }
        }
        Row {
            pixels: &self.line,
            beside: &self.beside,
        }
    }

    /// Gives back the memory. The next frame makes everything anew.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// How much memory it holds.
    pub(crate) fn bytes(&self) -> usize {
        self.soft.bytes()
            + self.shapes.iter().map(Shape::bytes).sum::<usize>()
            + self.row.bytes()
            + self.line.capacity() * size_of::<Px>()
            + self.beside.capacity()
    }
}

impl Doubled {
    fn bytes(&self) -> usize {
        let pixels = self.halves.iter().chain([&self.pixels]);
        self.mixed.capacity() * size_of::<u16>()
            + pixels.map(Vec::capacity).sum::<usize>() * size_of::<Px>()
    }
}

impl Soft {
    /// Where to look for what is in row `y` of the piece.
    fn down(&self, y: usize) -> Look {
        let [_, top] = self.at;
        Look::bent(whole(y) + top, 0, self.step, self.height)
    }

    /// The rows to look at for a pixel of row `y` of the piece, from which light is `bent` down.
    #[inline]
    fn pair(&self, y: i32, bent: i16) -> Pair<'_> {
        let [_, top] = self.at;
        let look = Look::bent(y + top, bent, self.step, self.height);
        Pair {
            above: line(&self.cells, look.first.into(), self.width),
            below: line(&self.cells, look.second.into(), self.width),
            share: look.share,
        }
    }

    /// The colour at column `x` of the piece, or as far from it as light is `bent` there.
    #[inline]
    fn cell(&self, rows: &Pair<'_>, x: i32, bent: i16) -> Fine {
        let [left, _] = self.at;
        let x = Look::bent(x + left, bent, self.step, self.width);
        let (first, second) = (usize::from(x.first), usize::from(x.second));
        let (right, down) = (u32::from(x.share), u32::from(rows.share));
        let [one, two] = [rows.above, rows.below].map(|row| (one(row, first), one(row, second)));
        let mut out = [0; 4];
        for (i, out) in out.iter_mut().enumerate() {
            let along =
                |(a, b): (Fine, Fine)| u32::from(a[i]) * (256 - right) + u32::from(b[i]) * right;
            #[expect(
                clippy::cast_possible_truncation,
                reason = "an average of such numbers"
            )]
            let mixed = ((along(one) * (256 - down) + along(two) * down) >> 16) as u16;
            *out = mixed;
        }
        out
    }
}

/// Two rows of the small picture, and how near to the second to look, in 256ths.
struct Pair<'a> {
    above: &'a [Fine],
    below: &'a [Fine],
    share: u16,
}

/// A number of pixels, which is never so large that it does not fit.
#[inline]
fn whole(side: usize) -> i32 {
    i32::try_from(side).unwrap_or(i32::MAX / 1024)
}

/// Makes a row of pixels out of two rows of cells, each of which stands for two by two. `share`,
/// in 256ths, says how near the second row is.
fn doubled(above: &[Fine], below: &[Fine], share: u16, to: &mut Doubled) {
    let Doubled {
        mixed,
        halves,
        pixels,
    } = to;
    let count = above.len();
    mixed.resize((count + 2) * 4, 0);
    for half in &mut *halves {
        half.resize(count, [0; 4]);
    }
    pixels.resize(count * 2, [0; 4]);
    let of_below = (share / 64).min(4);
    let of_above = 4 - of_below;
    let both = above.as_flattened().iter().zip(below.as_flattened());
    for (mixed, (above, below)) in mixed.iter_mut().skip(4).zip(both) {
        *mixed = (above * of_above + below * of_below + 2) / 4;
    }
    // The first and the last cell go on beyond the row
    mixed.copy_within(4..8, 0);
    mixed.copy_within(count * 4..count * 4 + 4, count * 4 + 4);
    let from = |at: usize| mixed.get(at..).unwrap_or_default().iter();
    let [left, right] = halves;
    for (half, others) in [(left, from(0)), (right, from(8))] {
        // The middle of a pixel is a quarter of a cell from the middle of its cell
        let to = half.as_flattened_mut().iter_mut();
        for (to, (here, other)) in to.zip(from(4).zip(others)) {
            *to = shown((here * 3 + other + 2) / 4);
        }
    }
    let [left, right] = halves;
    let halves = left.iter().zip(right.iter());
    for (to, (left, right)) in pixels.as_chunks_mut::<2>().0.iter_mut().zip(halves) {
        *to = [*left, *right];
    }
}

/// A colour of glass as the screen shows it.
#[expect(clippy::cast_possible_truncation, reason = "a byte is 32 of them")]
#[inline]
fn shown(c: u16) -> u8 {
    ((c + 16) >> 5) as u8
}

/// Lays `light` 255ths of the light on the rim over a pixel, which hides as much of what is behind
/// it as there is light.
#[inline]
pub(crate) fn lit(pixel: &mut Px, rim: &Rim, light: u8) {
    if light == 0 {
        return;
    }
    let [b, g, r, cover] = *pixel;
    let glass = [r, g, b].map(|c| f32::from(c) / 255.0);
    let [to_r, to_g, to_b] = rim.over(glass);
    let share = f32::from(light) / 255.0;
    let one = |from: u8, to: f32| {
        let from = f32::from(from) / 255.0;
        byte(from + (to - from) * share)
    };
    *pixel = [one(b, to_b), one(g, to_g), one(r, to_r), one(cover, 1.0)];
}
