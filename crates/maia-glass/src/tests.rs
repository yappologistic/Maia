//! What must be true of glass, whatever it lies on.

use crate::cpu::{Ground, Painter, Piece, Px};
use crate::glass::State;
use crate::model::{Look, LookKind};
use crate::paint::Placed;
use crate::scroll_edge::Side;
use crate::slot::Slot;

/// A picture in the order of the screen: blue, green, red, and nothing seen through it.
pub(crate) struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Picture {
    pub(crate) fn new(
        width: usize,
        height: usize,
        color: impl Fn(usize, usize) -> [u8; 3],
    ) -> Self {
        let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let pixels = places.flat_map(|(x, y)| {
            let [r, g, b] = color(x, y);
            [b, g, r, 255]
        });
        Self {
            width,
            height,
            pixels: pixels.collect(),
        }
    }

    pub(crate) fn at(&self, at: [i32; 2]) -> Ground<'_> {
        Ground {
            pixels: &self.pixels,
            stride: self.width * 4,
            width: self.width,
            height: self.height,
            skip: [0; 2],
            at,
        }
    }
}

pub(crate) const REST: Look = Look {
    kind: LookKind::Regular,
    state: State::Rest,
    dark: false,
    dusk: false,
    bar: false,
    active: true,
    flat: false,
    strong: false,
    strength: 1.0,
};

fn look(dark: bool) -> Look {
    Look {
        dark,
        dusk: dark,
        ..REST
    }
}

pub(crate) fn piece(look: Look, [width, height]: [usize; 2], radius: f32, scale: f32) -> Piece {
    let short = width.min(height) as f32 / scale;
    Piece {
        width,
        height,
        radii: [radius; 4],
        smooth: false,
        grown: 0.0,
        scale,
        material: look.material(short),
    }
}

pub(crate) fn painted(painter: &mut Painter, piece: Piece, ground: Ground<'_>) -> Vec<Px> {
    let Some(shape) = painter.begin(piece, ground, 0.5) else {
        return Vec::new();
    };
    (0..piece.height)
        .flat_map(|y| painter.line(shape, y).pixels.to_vec())
        .collect()
}

/// `ground` with the piece on it, which may reach out of it.
pub(crate) fn laid(piece: Piece, at: [i32; 2], ground: &Picture) -> Vec<u8> {
    let mut out = ground.pixels.clone();
    let mut painter = Painter::default();
    let Some(shape) = painter.begin(piece, ground.at(at), 0.5) else {
        return out;
    };
    for row in 0..piece.height {
        let y = at[1] + row as i32;
        if !(0..ground.height as i32).contains(&y) {
            continue;
        }
        let line = painter.line(shape, row);
        for (column, (px, beside)) in line.pixels.iter().zip(line.beside).enumerate() {
            let x = at[0] + column as i32;
            if (0..ground.width as i32).contains(&x) {
                let to = (y as usize * ground.width + x as usize) * 4;
                let to = (&mut out[to..to + 4]).try_into().unwrap();
                crate::paint::lay(to, *px, &piece.material.rim, *beside, 1.0);
            }
        }
    }
    out
}

/// Where two pictures begin to differ.
fn first_change(one: &[Px], other: &[Px]) -> Option<usize> {
    let longer = one.len().max(other.len());
    (0..longer).find(|i| one.get(*i) != other.get(*i))
}

/// The pixel in the middle of glass over one colour, as red, green and blue. `size` is in pixels
/// of half a point, but it is drawn in those of a whole one: the colour is the same.
fn middle(look: Look, size: [usize; 2], color: [u8; 3]) -> [u8; 3] {
    let size = size.map(|side| side / 2);
    let ground = Picture::new(size[0] + 80, size[1] + 80, |_, _| color);
    let mut painter = Painter::default();
    let shape = painter.begin(piece(look, size, 20.0, 1.0), ground.at([40, 40]), 0.5);
    let row = painter.line(shape.unwrap(), size[1] / 2);
    let [b, g, r, _] = row.pixels[size[0] / 2];
    [r, g, b]
}

/// Read from the toolbar of a file window of macOS 26.7 that is behind another.
#[test]
fn a_toolbar_in_a_window_behind_is_as_bright_as_that_of_macos() {
    for (dark, ground, grey) in [(false, 255, 247_u8), (true, 27, 39)] {
        let bar = Look {
            active: false,
            bar: true,
            ..look(dark)
        };
        let [r, g, b] = middle(bar, [200, 72], [ground; 3]);
        assert_eq!((r, b), (g, g));
        assert!(g.abs_diff(grey) <= 1, "dark {dark}: {g} and not {grey}");
    }
}

/// Read from the sidebar and the toolbar of a file window of macOS 26.7 behind another, where less
/// transparency is wanted. However strong glass is in a program, whoever wants that gets it.
#[test]
fn less_transparency_in_a_window_behind_is_as_bright_as_on_macos() {
    for (size, bar) in [([200, 72], true), ([424, 1480], false)] {
        for (active, grey) in [(true, 242), (false, 250)] {
            for strength in [1.0, 0.0] {
                let look = Look {
                    active,
                    bar,
                    flat: true,
                    strength,
                    ..look(false)
                };
                assert_eq!(
                    middle(look, size, [255; 3]),
                    [grey; 3],
                    "{size:?} {strength}"
                );
            }
        }
    }
}

/// A row of numbers that looks like chance and is the same every time.
pub(crate) struct Dice(pub u64);

impl Dice {
    fn roll(&mut self, below: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % below
    }

    pub(crate) fn whole(&mut self, below: usize) -> usize {
        self.roll(below as u64) as usize
    }
}

/// The greys were read from windows of macOS 26.7 with one grey behind the glass.
#[test]
fn glass_over_greys_is_as_bright_as_that_of_macos() {
    const GROUNDS: [u8; 5] = [0, 64, 128, 192, 255];
    for (dark, size, greys) in [
        (false, [320, 320], [179, 200, 219, 236, 250]),
        (false, [240, 240], [177, 197, 217, 234, 251]),
        (false, [180, 180], [175, 195, 214, 233, 252]),
        (false, [160, 160], [174, 194, 214, 233, 252]),
        (true, [320, 320], [16, 40, 60, 78, 93]),
        (true, [240, 240], [22, 41, 59, 76, 91]),
        (true, [180, 180], [26, 43, 60, 75, 90]),
        (true, [160, 160], [27, 44, 59, 75, 90]),
    ] {
        for (ground, grey) in GROUNDS.into_iter().zip(greys) {
            let [r, g, b] = middle(look(dark), size, [ground; 3]);
            assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1, "{r} {g} {b}");
            assert!(
                g.abs_diff(grey) <= 2,
                "dark {dark}, {size:?} over {ground}: {g} and not {grey}"
            );
        }
    }
}

/// The same with colours, on the thickest glass.
#[test]
fn glass_over_colours_has_the_colours_of_that_of_macos() {
    for (ground, light, dark) in [
        ([255, 0, 0], [255, 159, 159], [183, 0, 0]),
        ([0, 255, 0], [88, 255, 88], [0, 123, 0]),
        ([0, 0, 255], [173, 173, 255], [9, 9, 201]),
        ([0, 128, 255], [134, 227, 255], [0, 67, 156]),
        ([128, 128, 0], [223, 223, 129], [64, 64, 0]),
        ([255, 128, 128], [255, 206, 206], [135, 50, 50]),
    ] {
        for (is_dark, color) in [(false, light), (true, dark)] {
            let here = middle(look(is_dark), [330, 330], ground);
            for (here, there) in here.into_iter().zip(color) {
                assert!(
                    here.abs_diff(there) <= 2,
                    "dark {is_dark}, {ground:?}: {here} and not {there}"
                );
            }
        }
    }
}

/// The contrast of `ink` on glass of the colour `glass`.
fn contrast(ink: rune::Color, glass: [u8; 3]) -> f32 {
    let part = |byte: u8| rune::color::srgb_decode(f32::from(byte) / 255.0);
    let luminance = |[r, g, b]: [u8; 3]| 0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b);
    let over = crate::glass::encoded(ink.r) * 255.0;
    let text = glass.map(|c| (f32::from(c) + (over - f32::from(c)) * ink.a + 0.5) as u8);
    let (a, b) = (luminance(glass), luminance(text));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn around(dark: bool) -> crate::Environment {
    crate::Environment {
        dark,
        ..crate::Environment::default()
    }
}

/// Text on glass reads over whatever colour lies behind it.
#[test]
fn ink_reads_on_glass_over_every_colour() {
    for (dark, wishes) in [false, true]
        .into_iter()
        .flat_map(|d| (0..8).map(move |w| (d, w)))
    {
        let around = crate::Environment {
            active: wishes & 1 == 0,
            ..around(dark)
        };
        let ink = crate::Glass::regular().ink(around).primary;
        let look = Look {
            active: around.active,
            flat: wishes & 2 != 0,
            strong: wishes & 4 != 0,
            ..look(dark)
        };
        for (width, height) in [(80, 72), (160, 160), (200, 200)] {
            // The formula says over which of 729 colours it is the hardest, and that one is painted
            let tone = look.material(height as f32 / 2.0).tone;
            let hard = |ground: [u8; 3]| {
                let color = ground.map(|c| f32::from(c) / 255.0);
                let glass = tone.over(color, color);
                contrast(ink, glass.map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8))
            };
            let worst = (0..729)
                .map(|color| {
                    [color / 81, color / 9 % 9, color % 9].map(|c: u32| (c * 255 / 8) as u8)
                })
                .min_by(|one, other| hard(*one).total_cmp(&hard(*other)))
                .unwrap();
            let painted = contrast(ink, middle(look, [width, height], worst));
            assert!(
                hard(worst) >= 4.5 && painted >= 4.5,
                "{look:?}, {height} high, over {worst:?}: {painted:.2}"
            );
        }
    }
}

/// On glass of any colour too, where the ground is as light or dark as the window.
#[test]
fn ink_reads_on_glass_of_every_colour() {
    let part = |byte: u8| rune::color::srgb_decode(f32::from(byte) / 255.0);
    let levels = [0, 40, 90, 122, 180, 255];
    for dark in [false, true] {
        for color in 0..216 {
            let tint = [color / 36, color / 6 % 6, color % 6].map(|i: usize| levels[i]);
            let [r, g, b] = tint.map(part);
            let glass = crate::Glass::tinted(rune::Color { r, g, b, a: 1.0 });
            let tinted = Look {
                kind: LookKind::Tinted(tint.map(|c| f32::from(c) / 255.0)),
                ..look(dark)
            };
            let ground = if dark { 30 } else { 255 };
            // Where no glass is drawn, it is the plain colour
            let here = if crate::DRAWN {
                middle(tinted, [80, 72], [ground; 3])
            } else {
                tint
            };
            let contrast = contrast(glass.ink(around(dark)).primary, here);
            assert!(
                contrast >= 4.5,
                "dark {dark}, {tint:?}: {here:?} {contrast:.2}"
            );
        }
    }
}

/// Whatever a place asks for, whatever its size and wherever it lies: no panic, and every row is
/// as wide as the piece.
#[test]
fn any_piece_over_any_ground_is_painted_without_a_fault() {
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    let mut painter = Painter::default();
    for _ in 0..400 {
        let noise = dice.roll(u64::MAX);
        let ground = Picture::new(1 + dice.whole(90), 1 + dice.whole(90), |x, y| {
            let mut dice = Dice(noise | 1 | (x as u64) << 20 | (y as u64) << 40);
            [
                dice.roll(256) as u8,
                dice.roll(256) as u8,
                dice.roll(256) as u8,
            ]
        });
        let data = [0; 4].map(|_: u8| f32::from_bits(dice.roll(1 << 32) as u32));
        let Slot::Piece(mut look) = Slot::of(data) else {
            continue;
        };
        let odd = [f32::NAN, f32::INFINITY, -1.0, 0.0, 1e30];
        if dice.roll(8) == 0 {
            look.strength = odd[dice.whole(odd.len())];
        }
        let size = [1 + dice.whole(130), 1 + dice.whole(130)];
        let scale = [0.7, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0][dice.whole(7)];
        let radius = [0.0, 3.5, 20.0, 9999.0][dice.whole(4)];
        let mut piece = piece(look, size, radius, scale);
        piece.smooth = dice.roll(2) == 0;
        let at = [dice.whole(300) as i32 - 150, dice.whole(300) as i32 - 150];
        let all = painted(&mut painter, piece, ground.at(at));
        assert_eq!(all.len(), size[0] * size[1]);
        let anew = painted(&mut Painter::default(), piece, ground.at(at));
        assert_eq!(first_change(&all, &anew), None, "{piece:?}");
    }
}

/// A piece that reaches past a side of the window, or lies beyond it, sees the outermost pixels
/// there, so over one colour it looks as it does inside. Of a window without any pixels, as it may
/// be while it is resized, nothing is painted.
#[test]
fn a_piece_past_each_side_of_the_window_looks_as_inside() {
    let (wide, high) = (37, 23);
    let window = Picture::new(wide, high, |_, _| [200, 90, 30]);
    for size in [[200, 72], [360, 340]] {
        let piece = piece(look(true), size, 30.0, 2.0);
        let all = Picture::new(size[0] + 400, size[1] + 400, |_, _| [200, 90, 30]);
        let inside = painted(&mut Painter::default(), piece, all.at([200, 200]));
        // One row or column of it is left in the window, then it is just outside, then far away
        let past = |more: i32| {
            let [w, h] = size.map(|side| 1 - side as i32 - more);
            let (right, foot) = (wide as i32 - 1 + more, high as i32 - 1 + more);
            [[w, 0], [0, h], [right, 0], [0, foot], [w, h], [right, foot]]
        };
        for at in [0, 1, 2, 7, 500].into_iter().flat_map(past) {
            let outside = painted(&mut Painter::default(), piece, window.at(at));
            assert_eq!(first_change(&inside, &outside), None, "{size:?} at {at:?}");
        }
        for (width, height) in [(0, high), (wide, 0), (0, 0)] {
            let empty = Ground {
                width,
                height,
                ..window.at([0, 0])
            };
            assert!(Painter::default().begin(piece, empty, 0.12).is_none());
        }
    }
}

/// What is no number, is too large or is nothing becomes a colour all the same.
#[test]
fn tones_are_numbers_for_every_height() {
    for height in [f32::NAN, f32::INFINITY, -5.0, 0.0, 1e-9, 64.0, 1e30] {
        for dark in [false, true] {
            let material = look(dark).material(height);
            let color = material.tone.over([1.0, 0.0, 0.5], [0.0, 1.0, 0.5]);
            assert!(color.iter().all(|c| c.is_finite()), "{height}: {color:?}");
            assert!(material.lens_depth.is_finite() && material.lens_reach.is_finite());
        }
    }
}

fn busy(x: usize, y: usize) -> [u8; 3] {
    let wave = |by: usize| (x.wrapping_mul(by) % 256) as u8;
    [
        wave(3),
        if x / 7 % 2 == y / 5 % 2 { 230 } else { 20 },
        wave(5),
    ]
}

/// A window that is moved, or a list that scrolls by whole pixels, does not make glass shimmer.
#[test]
fn glass_moved_by_whole_pixels_with_its_ground_is_the_same() {
    for (size, scale) in [([300, 72], 2.0), ([260, 220], 2.0), ([120, 90], 1.0)] {
        let piece = piece(look(true), size, 24.0, scale);
        let ground = Picture::new(size[0] + 60, size[1] + 60, busy);
        let first = painted(&mut Painter::default(), piece, ground.at([30, 30]));
        // The same pixels further in a wider picture, in rows that are longer
        let (right, down) = (17, 9);
        let wider = Picture::new(size[0] + 200, size[1] + 100, |x, y| {
            busy(x.wrapping_sub(right), y.wrapping_sub(down))
        });
        let from = (down * wider.width + right) * 4;
        let cut = Ground {
            skip: [0; 2],
            pixels: &wider.pixels[from..],
            stride: wider.width * 4,
            width: ground.width,
            height: ground.height,
            at: [30, 30],
        };
        assert_eq!(
            first_change(&first, &painted(&mut Painter::default(), piece, cut)),
            None
        );
    }
}

/// What was painted before leaves no trace, and the second time is as the first.
#[test]
fn the_same_glass_over_the_same_ground_is_the_same_picture() {
    let (small, large) = (
        piece(look(true), [200, 72], 36.0, 2.0),
        piece(look(false), [420, 380], 48.0, 2.0),
    );
    let ground = Picture::new(480, 440, busy);
    let mut used = Painter::default();
    let first = painted(&mut used, small, ground.at([20, 20]));
    painted(&mut used, large, ground.at([30, 30]));
    assert_eq!(
        first_change(&first, &painted(&mut used, small, ground.at([20, 20]))),
        None
    );
    assert_eq!(
        first_change(
            &first,
            &painted(&mut Painter::default(), small, ground.at([20, 20]))
        ),
        None
    );
}

/// The corners are left out, the middle is whole, and both halves mirror each other.
#[test]
fn a_capsule_covers_its_shape_and_nothing_else() {
    let (width, height) = (200, 72);
    let ground = Picture::new(260, 132, |_, _| [128; 3]);
    let capsule = piece(look(false), [width, height], 9999.0, 2.0);
    let all = painted(&mut Painter::default(), capsule, ground.at([30, 30]));
    let cover = |x: usize, y: usize| all[y * width + x][3];
    for y in 0..height {
        for x in 0..width {
            assert_eq!(cover(x, y), cover(width - 1 - x, y));
            assert_eq!(cover(x, y), cover(x, height - 1 - y));
            let (half, center) = (height as f32 / 2.0, x as f32 + 0.5);
            let across = (half - center).max(center - (width as f32 - half)).max(0.0);
            let inside = half - across.hypot(y as f32 + 0.5 - half);
            if inside > 1.0 {
                assert_eq!(cover(x, y), 255, "{x} {y}");
            } else if inside < -1.0 {
                assert_eq!(cover(x, y), 0, "{x} {y}");
            }
        }
    }
}

/// What is not needed any more is given back.
#[test]
fn an_emptied_painter_holds_nothing() {
    let ground = Picture::new(480, 440, busy);
    let mut painter = Painter::default();
    painted(
        &mut painter,
        piece(look(false), [420, 380], 48.0, 2.0),
        ground.at([30, 30]),
    );
    assert!(painter.bytes() > 0);
    painter.clear();
    assert_eq!(painter.bytes(), 0);
}

/// Glass of this size in points, ten points from the corner of a window, as Rune hands it over.
pub(crate) fn handed_over(look: Look, [width, height]: [f32; 2]) -> Placed {
    let instance = rune::render::Instance {
        rect: [20.0, 20.0, width * 2.0, height * 2.0],
        params: [0.0, 0.0, 0.0, 2.0],
        radii: [height.min(40.0); 4],
        uv: Slot::Piece(look).packed(),
        ..rune::render::Instance::end_layer()
    };
    Placed::of(&instance, [0.0; 2]).unwrap()
}

/// Glass over one colour: the green of the rows from two pixels above it to `deep` pixels below its
/// edge, in its middle.
fn down_the_edge(look: Look, size @ [width, height]: [f32; 2], ground: u8, deep: usize) -> Vec<u8> {
    let placed = handed_over(look, size);
    let [wide, high] = [width as usize * 2 + 40, height as usize * 2 + 40];
    let under = Picture::new(wide, high, |_, _| [ground; 3]);
    let Placed { piece, at, .. } = placed;
    let all = laid(piece, at, &under);
    let row = |y: usize| all[(y * wide + wide / 2) * 4 + 1];
    (18..20 + deep).map(row).collect()
}

/// A round piece of 300 points over one colour: what lies at its very edge at the top, and a pixel
/// further in. There the ground beside it plays no part.
#[test]
fn light_on_the_rim_has_the_colours_of_that_of_macos() {
    for (dark, ground, of_macos) in [
        (false, [0; 3], [[235; 3], [212; 3]]),
        (false, [128; 3], [[246, 247, 247], [236; 3]]),
        (false, [255, 128, 0], [[255, 243, 103], [255, 230, 108]]),
        (false, [0, 128, 255], [[136, 251, 255], [136, 242, 255]]),
        (false, [64, 128, 64], [[197, 251, 197], [191, 242, 191]]),
        (true, [0; 3], [[51; 3], [36; 3]]),
        (true, [128; 3], [[110; 3], [88; 3]]),
        (true, [255; 3], [[154; 3], [128; 3]]),
        (true, [255, 128, 0], [[233, 81, 0], [193, 69, 0]]),
        (true, [0, 128, 255], [[0, 129, 236], [0, 103, 203]]),
        (true, [128, 64, 191], [[171, 49, 229], [131, 42, 184]]),
    ] {
        let under = Picture::new(640, 640, |_, _| ground);
        let all = laid(piece(look(dark), [600, 600], 300.0, 2.0), [20, 20], &under);
        for (row, theirs) in [20, 21].into_iter().zip(of_macos) {
            let [b, g, r, _] = *all[(row * 640 + 320) * 4..].first_chunk().unwrap();
            let ours = [r, g, b];
            let far = ours.iter().zip(theirs).map(|(a, b)| a.abs_diff(b));
            assert!(
                far.max().is_some_and(|far| far <= 4),
                "dark {dark} over {ground:?}, row {row}: {ours:?} and not {theirs:?}"
            );
        }
    }
}

/// The same over grey where the edge runs from corner to corner of a pixel: one that the glass covers
/// in part, one that it covers, and one behind the light.
#[test]
fn a_slanted_edge_is_as_bright_as_that_of_macos() {
    for (dark, ground, of_macos) in [(false, 124, [151, 244, 219]), (true, 121, [123, 103, 60])] {
        let under = Picture::new(640, 640, |_, _| [ground; 3]);
        let all = laid(piece(look(dark), [600, 600], 300.0, 2.0), [20, 20], &under);
        // Half a pixel outside, where the diagonal crosses the circle
        let ours = [107, 108, 109].map(|at| all[(at * 640 + at) * 4 + 1]);
        println!("dark {dark}: {ours:?}, macOS {of_macos:?}");
        let far = ours.iter().zip(of_macos).map(|(a, b)| a.abs_diff(b));
        assert!(far.max().is_some_and(|far| far <= 5), "{ours:?}");
    }
}

/// A group of a toolbar where the settings of macOS ask for less transparency or more contrast:
/// two pixels above it, and the first four of it.
#[test]
fn less_transparency_and_more_contrast_look_as_on_macos() {
    for (dark, flat, strong, ground, of_macos) in [
        (false, true, false, 247, [247, 247, 253, 249, 242, 242]),
        (true, true, false, 30, [30, 30, 46, 35, 20, 20]),
        (false, false, true, 247, [247, 130, 13, 133, 248, 248]),
        (true, false, true, 27, [27, 130, 231, 126, 21, 21]),
    ] {
        let look = Look {
            flat,
            strong,
            bar: true,
            ..look(dark)
        };
        let ours = down_the_edge(look, [120.0, 36.0], ground, 4);
        println!("dark {dark} flat {flat} strong {strong}: {ours:?}, macOS {of_macos:?}");
        let far = ours.iter().zip(of_macos).map(|(a, b)| a.abs_diff(b));
        assert!(far.max().is_some_and(|far| far <= 3), "{ours:?}");
    }
}

/// A menu over black, grey and white with these settings.
#[test]
fn a_menu_with_these_settings_is_as_bright_as_that_of_macos() {
    for (dark, flat, of_macos) in [
        (false, true, [242, 242, 242]),
        (true, true, [20, 20, 20]),
        (false, false, [231, 239, 247]),
        (true, false, [14, 35, 55]),
    ] {
        for (ground, theirs) in [0, 128, 255].into_iter().zip(of_macos) {
            let look = Look {
                flat,
                strong: !flat,
                ..look(dark)
            };
            let [ours, ..] = middle(look, [252, 376], [ground; 3]);
            println!("dark {dark} flat {flat} over {ground}: {ours}, macOS {theirs}");
            assert!(
                ours.abs_diff(theirs) <= 2,
                "over {ground}: {ours} and not {theirs}"
            );
        }
    }
}

/// A place travels as four numbers and arrives as it was sent.
#[test]
fn a_slot_arrives_as_it_was_sent() {
    for kind in [
        LookKind::Regular,
        LookKind::Clear,
        LookKind::Dimmed,
        LookKind::Tinted([1.0, 0.0, 0.2]),
    ] {
        for state in [State::Rest, State::Hovered, State::Pressed] {
            for bits in 0..32 {
                let slot = Slot::Piece(Look {
                    kind,
                    state,
                    active: bits & 1 == 0,
                    bar: bits & 4 == 0,
                    flat: bits & 8 == 0,
                    strong: bits & 16 == 0,
                    ..look(bits & 2 == 0)
                });
                assert_eq!(Slot::of(slot.packed()), slot);
            }
        }
    }
    for side in [Side::Top, Side::Bottom] {
        for hard in [false, true] {
            let ground = [0.2, 0.4, 1.0];
            let edge = Slot::Edge { ground, side, hard };
            assert_eq!(Slot::of(edge.packed()), edge);
        }
    }
}
