//! Text drawn with a font that is not installed.

use std::fmt::{self, Write as _};
use std::path::Path;
use std::sync::Arc;

use rune_font::{FontRef, GlyphId, GlyphScratch, GposKern, Kern, OutlineSink};
use rune_svg::aaa::{Rule, fill};
use rune_svg::path_stroke::PathBuilder;

use super::{unpack, whole};
use crate::pixels::Pixels;

/// The longest line and the largest size, in pixels. Beyond it the drawing would be cut.
const LONGEST: f32 = 8000.0;
const LARGEST_SIZE: f32 = 1000.0;

/// A line of text as how much of each pixel it covers, for the interface to give a colour.
#[derive(Clone, PartialEq, Eq)]
pub struct Line {
    /// Pixels across.
    pub width: u32,
    /// Pixels down, the space above and below the letters included.
    pub height: u32,
    /// 0 to 255 for each pixel, rows from the top without gaps.
    pub coverage: Arc<[u8]>,
}

impl Line {
    fn at(&self, x: u32, y: u32) -> u8 {
        let index = y as usize * self.width as usize + x as usize;
        let inside = x < self.width;
        self.coverage
            .get(index)
            .copied()
            .filter(|_| inside)
            .unwrap_or(0)
    }

    /// The line in white, with its coverage as alpha.
    pub fn pixels(&self) -> Option<Pixels> {
        let rgba: Vec<u8> = self
            .coverage
            .iter()
            .flat_map(|&alpha| [255, 255, 255, alpha])
            .collect();
        Pixels::new(self.width, self.height, rgba)
    }
}

impl fmt::Debug for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Line({} × {})", self.width, self.height)
    }
}

/// Writes with one font.
pub(super) struct Pen<'a> {
    font: &'a FontRef<'a>,
    /// Above and below the line the letters stand on, for a size of one.
    ascent: f32,
    descent: f32,
    unit: f32,
    kern: Option<Kern<'a>>,
    pairs: Option<GposKern<'a>>,
    scratch: GlyphScratch,
}

impl<'a> Pen<'a> {
    /// None when the font lacks what every font has.
    pub(super) fn new(font: &'a FontRef<'a>) -> Option<Self> {
        let unit = 1.0 / f32::from(font.head().ok()?.units_per_em.max(16));
        let across = font.hhea().ok()?;
        let (mut ascent, mut descent) = (f32::from(across.ascender), f32::from(across.descender));
        if ascent - descent < 1.0 {
            (ascent, descent) = (0.8 / unit, -0.2 / unit);
        }
        Some(Self {
            font,
            ascent: (ascent * unit).clamp(0.0, 4.0),
            descent: (descent * unit).clamp(-4.0, 0.0),
            unit,
            kern: font.kern().ok().flatten(),
            pairs: font.gpos_kern().ok().flatten(),
            scratch: GlyphScratch::new(),
        })
    }

    /// The glyphs of `text` with where each begins, and where the line ends, in font units.
    fn places(&self, text: &str) -> Option<(Vec<(GlyphId, f32)>, f32)> {
        let map = self.font.cmap().ok()?;
        let widths = self.font.hmtx().ok()?;
        let mut places = vec![];
        let mut x = 0.0;
        let mut last = None;
        for letter in text.chars() {
            let glyph = map.map(letter).unwrap_or_default();
            if let Some(last) = last {
                let closer = match (&self.pairs, &self.kern) {
                    (Some(pairs), _) => pairs.pair_value(last, glyph),
                    (None, Some(kern)) => kern.pair_value(last, glyph),
                    (None, None) => 0,
                };
                x += f32::from(closer);
            }
            places.push((glyph, x));
            x += f32::from(widths.advance(glyph).unwrap_or(0));
            last = Some(glyph);
        }
        Some((places, x))
    }

    /// The outline of `letter` as the `d` of a path, in the middle of a square of `side` that is
    /// as large as its letters are said to be. `None` when the font does not have it, or has
    /// nothing to show for it.
    pub(super) fn outline(&mut self, letter: char, side: f32) -> Option<String> {
        let glyph = self.font.cmap().ok()?.map(letter)?;
        let scale = side * self.unit;
        let wide = self.font.hmtx().ok()?.advance(glyph).unwrap_or(0);
        let mut written = Written {
            text: String::new(),
            left: (side - f32::from(wide) * scale) / 2.0,
            top: side * (1.0 + self.ascent + self.descent) / 2.0,
        };
        self.font
            .outline_glyph_scaled(glyph, &[], scale, &mut self.scratch, &mut written)
            .ok()?;
        (!written.text.is_empty()).then_some(written.text)
    }

    /// `text` in letters of `size` pixels. None when nothing of it can be seen.
    pub(super) fn line(&mut self, text: &str, size: f32) -> Option<Line> {
        if !size.is_finite() {
            return None;
        }
        let size = size.clamp(1.0, LARGEST_SIZE);
        let scale = size * self.unit;
        let (places, end) = self.places(text)?;
        let width = (end * scale).ceil().clamp(0.0, LONGEST) as u32 + 2;
        let height = ((self.ascent - self.descent) * size).ceil().max(1.0) as u32;
        let mut outline = Trace {
            path: PathBuilder::new(),
            x: 0.0,
            y: self.ascent * size,
            most: width as f32 + size,
        };
        for (glyph, x) in places {
            outline.x = x * scale;
            // One damaged glyph leaves a gap and the others stand.
            let _ =
                self.font
                    .outline_glyph_scaled(glyph, &[], scale, &mut self.scratch, &mut outline);
        }
        let outline = outline.path.finish()?;
        let mut coverage = vec![0; width as usize * height as usize];
        fill(
            &outline,
            Rule::NonZero,
            width as usize,
            height as usize,
            &mut coverage,
        );
        coverage.iter().any(|&alpha| alpha > 0).then(|| Line {
            width,
            height,
            coverage: coverage.into(),
        })
    }
}

/// Writes an outline as the `d` of a path, in tenths of a unit at the finest.
struct Written {
    text: String,
    left: f32,
    top: f32,
}

impl Written {
    fn add(&mut self, letter: char, points: &[(f32, f32)]) {
        self.text.push(letter);
        for (x, y) in points {
            let tenths = |value: f32| (value.clamp(-9e3, 9e3) * 10.0).round() / 10.0;
            let (x, y) = (tenths(self.left + x), tenths(self.top - y));
            // Writing into a text cannot fail.
            let _ = write!(self.text, "{x} {y} ");
        }
    }
}

impl OutlineSink for Written {
    fn move_to(&mut self, x: f32, y: f32) {
        self.add('M', &[(x, y)]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.add('L', &[(x, y)]);
    }

    fn quad_to(&mut self, bend_x: f32, bend_y: f32, x: f32, y: f32) {
        self.add('Q', &[(bend_x, bend_y), (x, y)]);
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.add('C', &[(ax, ay), (bx, by), (x, y)]);
    }

    fn close(&mut self) {
        self.text.push('Z');
    }
}

/// Takes a glyph's outline, which has up as up, to its place in the line.
struct Trace {
    path: PathBuilder,
    x: f32,
    y: f32,
    /// How far out a damaged outline may go.
    most: f32,
}

impl Trace {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let within = |value: f32| value.clamp(-LARGEST_SIZE, self.most);
        (within(self.x + x), within(self.y - y))
    }
}

impl OutlineSink for Trace {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.line_to(x, y);
    }

    fn quad_to(&mut self, bend_x: f32, bend_y: f32, x: f32, y: f32) {
        let (bend, end) = (self.at(bend_x, bend_y), self.at(x, y));
        self.path.quad_to(bend.0, bend.1, end.0, end.1);
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (a, b, end) = (self.at(ax, ay), self.at(bx, by), self.at(x, y));
        self.path.cubic_to(a.0, a.1, b.0, b.1, end.0, end.1);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

/// The thumbnail of a font: "Ag", written in it on a small card of paper with `side` pixels a
/// side, so that a folder of fonts reads at a glance.
pub fn tile(path: &Path, side: u32) -> Option<Pixels> {
    const PAPER: [f32; 3] = [244.0, 241.0, 234.0];
    const INK: [f32; 3] = [36.0, 36.0, 38.0];
    let side = side.clamp(32, 512);
    let (bytes, _) = whole(path).ok()?;
    let plain = unpack::plain(&bytes).ok()?;
    let font = FontRef::from_index(&plain, 0).ok()?;
    let mut pen = Pen::new(&font)?;
    let edge = side as f32;
    let mut line = pen.line("Ag", edge * 0.42)?;
    // A wide font is made smaller, so that its letters stay on the card.
    let widest = edge * 0.8;
    if line.width as f32 > widest {
        line = pen.line("Ag", edge * 0.42 * widest / line.width as f32)?;
    }
    let left = (side as i32 - line.width as i32) / 2;
    let top = (side as i32 - line.height as i32) / 2;
    let mut rgba = Vec::with_capacity(side as usize * side as usize * 4);
    for y in 0..side {
        for x in 0..side {
            let inside = u32::try_from(x as i32 - left).ok();
            let ink = inside
                .zip(u32::try_from(y as i32 - top).ok())
                .map_or(0, |(x, y)| line.at(x, y));
            let ink = f32::from(ink) / 255.0;
            for (paper, letters) in PAPER.into_iter().zip(INK) {
                rgba.push((paper + (letters - paper) * ink).round() as u8);
            }
            rgba.push((card(x as f32, y as f32, edge) * 255.0) as u8);
        }
    }
    Pixels::new(side, side, rgba)
}

/// How much of a pixel lies on the card, whose corners are round.
fn card(x: f32, y: f32, edge: f32) -> f32 {
    let round = edge * 0.12;
    let (x, y) = (x + 0.5, y + 0.5);
    let out = (x - x.clamp(round, edge - round)).hypot(y - y.clamp(round, edge - round));
    (round - out + 0.5).clamp(0.0, 1.0)
}
