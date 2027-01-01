//! Glass painted by the processor.
//!
//! The ground is blurred in a small picture, which already has the colours of glass. Every pixel
//! of the piece then takes one look at it: those in the middle where they are, and those near the
//! rim further in, as the rim bends light. Where that is and how the light falls is kept in a
//! table from one frame to the next.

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
    /// Where each column looks straight through.
    straight: Vec<Look>,
    used: u64,
}

/// Between which two pixels of the small picture to look, and how near to the second, in 256ths.
#[derive(Clone, Copy, Default)]
struct Look {
    first: u16,
    second: u16,
    share: i32,
}

/// Paints pieces of glass and keeps what the next frame can use again.
#[derive(Default)]
pub(crate) struct Painter {
    soft: Soft,
    shapes: Vec<Shape>,
    row: Vec<Fine>,
    line: Vec<Px>,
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
    /// At `place` pixels, in a small picture of `count` cells that stand for `step` pixels each.
    fn at(place: f32, step: usize, count: usize) -> Self {
        let last = count.saturating_sub(1);
        let cell = (place / px(step) - 0.5).clamp(0.0, px(last));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it lies between nothing and the last cell"
        )]
        let (first, share) = (cell as usize, (cell.fract() * 256.0) as i32);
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
            .fold(lens.depth, f32::max);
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
            straight: (0..piece.width)
                .map(|x| Look::at(px(x) + 0.5 + offset(small.from), small.step, small.width))
                .collect(),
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
        self.spots.capacity() * size_of::<Spot>() + self.straight.capacity() * size_of::<Look>()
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
    let bend = lens.bend(near.depth.max(0.0));
    let light = lens.light(near.depth);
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
        light: facing.map(|facing| byte(light * facing)),
        cover: byte(cover(near.depth)),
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
    pub(crate) fn line(&mut self, shape: usize, y: usize) -> &[Px] {
        self.line.clear();
        let Some(shape) = self.shapes.get(shape) else {
            return &self.line;
        };
        let Some((piece, _)) = shape.of else {
            return &self.line;
        };
        let height = piece.height;
        let from_top = y * 2 < height;
        let down = if from_top { y } else { height - 1 - y };
        let soft = &self.soft;
        let middle = soft.down(px(y) + 0.5);
        let above = line(&soft.cells, middle.first.into(), soft.width);
        let below = line(&soft.cells, middle.second.into(), soft.width);
        self.row.clear();
        let between = above.iter().zip(below);
        self.row
            .extend(between.map(|(a, b)| mix(*a, *b, middle.share)));
        let row = &self.row[..];
        self.line.extend(shape.straight.iter().map(|look| {
            let (a, b) = (one(row, look.first.into()), one(row, look.second.into()));
            shown(mix(a, b, look.share), 255)
        }));
        let rim = &piece.material.rim;
        let paint = |pixel: &mut Px, x: usize, spot: &Spot, left: bool| {
            let [across, down] = spot.bend.map(|bend| f32::from(bend) / PARTS);
            let across = if left { across } else { -across };
            let down = if from_top { down } else { -down };
            *pixel = shown(
                soft.cell(px(x) + 0.5 + across, px(y) + 0.5 + down),
                spot.cover,
            );
            let [falls, passes] = spot.light;
            lit(pixel, rim, if left == from_top { falls } else { passes });
        };
        let (left, right) = if from_top { (0, 1) } else { (3, 2) };
        let spots = shape.spots(left, down).iter();
        for ((x, pixel), spot) in self.line.iter_mut().enumerate().zip(spots) {
            paint(pixel, x, spot, true);
        }
        let spots = shape.spots(right, down).iter();
        for ((x, pixel), spot) in self.line.iter_mut().enumerate().rev().zip(spots) {
            paint(pixel, x, spot, false);
        }
        &self.line
    }

    /// Gives back the memory. The next frame makes everything anew.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// How much memory it holds.
    pub(crate) fn bytes(&self) -> usize {
        self.soft.bytes()
            + self.shapes.iter().map(Shape::bytes).sum::<usize>()
            + self.row.capacity() * size_of::<Fine>()
            + self.line.capacity() * size_of::<Px>()
    }
}

impl Soft {
    /// Where to look for what is `place` pixels below the top of the piece.
    fn down(&self, place: f32) -> Look {
        let [_, top] = self.at;
        Look::at(place + offset(top), self.step, self.height)
    }

    /// The colour at a place in the piece, in pixels.
    fn cell(&self, across: f32, down: f32) -> Fine {
        let [left, _] = self.at;
        let x = Look::at(across + offset(left), self.step, self.width);
        let y = self.down(down);
        let at = |y: u16| {
            let row = line(&self.cells, y.into(), self.width);
            mix(one(row, x.first.into()), one(row, x.second.into()), x.share)
        };
        mix(at(y.first), at(y.second), y.share)
    }
}

/// `share` 256ths of the way from `a` to `b`.
#[inline]
fn mix(a: Fine, b: Fine, share: i32) -> Fine {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "it lies between two that fit"
    )]
    let one = |a: i16, b: i16| {
        let (from, to) = (i32::from(a), i32::from(b));
        (from + (((to - from) * share) >> 8)) as i16
    };
    let ([a0, a1, a2, a3], [b0, b1, b2, b3]) = (a, b);
    [one(a0, b0), one(a1, b1), one(a2, b2), one(a3, b3)]
}

/// A colour of glass as the screen shows it.
#[inline]
fn shown([r, g, b, _]: Fine, cover: u8) -> Px {
    #[expect(clippy::cast_sign_loss, reason = "it is brought into the range first")]
    let one = |c: i16| ((i32::from(c) + 32) >> 6).clamp(0, 255) as u8;
    [one(b), one(g), one(r), cover]
}

/// Lays `light` 255ths of the light on the rim over a pixel.
fn lit(pixel: &mut Px, rim: &Rim, light: u8) {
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
    *pixel = [one(b, to_b), one(g, to_g), one(r, to_r), cover];
}
