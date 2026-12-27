//! The graph beside the history, a row at a time.

use maia_git::history::{LANES, Row};
use maia_ui::Look;
use rune::{Color, El, LineCap, Shape};

/// How far apart two lanes are, and how far the first is from the edge.
const LANE: f32 = 12.0;
const EDGE: f32 = 26.0;
/// Room after the last lane.
const END: f32 = 12.0;
/// The width of a line.
const LINE: f32 = 1.6;

/// The colours of lanes after the first, which has the accent.
const HUES: [[u32; 2]; 7] = [
    [0x00b4_5cc4, 0x00d1_8ce0],
    [0x001f_9d63, 0x0062_c894],
    [0x00c4_7a12, 0x00e0_ad5c],
    [0x00d1_4f7a, 0x00f0_8dab],
    [0x0021_94ad, 0x0066_c4d9],
    [0x007c_64d6, 0x00a9_96f2],
    [0x008a_7a1f, 0x00c9_ba62],
];

/// What stands at a commit's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    /// A dot.
    Commit,
    /// A small ring: two lines come together.
    Merge,
    /// A dot in a ring: HEAD is here.
    Head,
    /// A hollow ring on a dotted line: what is not committed yet.
    Uncommitted,
}

/// The width of a graph with `lanes` lanes.
pub fn width(lanes: u8) -> f32 {
    EDGE + END + f32::from(lanes.max(1) - 1) * LANE
}

fn color(look: &Look, lane: u8) -> Color {
    let c = &look.colors;
    if lane >= LANES {
        return c.faint;
    }
    let hue = lane.checked_sub(1).and_then(|at| HUES.get(usize::from(at)));
    hue.map_or(c.accent, |hue| c.either(*hue))
}

fn across(lane: u8) -> f32 {
    EDGE + f32::from(lane) * LANE
}

/// One row, `high` points high, with room for `lanes` lanes.
///
/// `is_after` says that what is not committed yet is in the row above.
pub fn row(look: &Look, row: Row, node: Node, is_after: bool, lanes: u8, high: f32) -> El {
    let colors: Vec<Color> = (0..=LANES).map(|lane| color(look, lane)).collect();
    let of = move |lane: u8| colors.get(usize::from(lane)).copied().unwrap_or_default();
    let (accent, sheet) = (look.colors.accent, look.colors.sheet);
    let wide = width(lanes);
    rune::el()
        .size(wide, high)
        .a11y_hidden()
        .shape_with(move |[_, high], _| {
            let middle = high / 2.0;
            let own = across(row.lane);
            let mut shape = Shape::new();
            for lane in row.passing.iter() {
                let x = across(lane);
                shape = shape.line([x, 0.0], [x, high], LINE, LineCap::Butt, of(lane));
            }
            // A line changes its lane in one bend, in the colour of the branch it belongs to.
            for lane in row.joining.iter() {
                let x = across(lane);
                let bend = format!("M{x} 0C{x} {middle} {own} {} {own} {middle}", middle * 0.4);
                shape = shape.stroke_svg(&bend, LINE, LineCap::Round, of(lane));
            }
            for lane in row.leaving.iter() {
                let x = across(lane);
                if lane == row.lane {
                    let ends = ([own, middle], [own, high]);
                    shape = shape.line(ends.0, ends.1, LINE, LineCap::Butt, of(lane));
                } else {
                    let low = middle + middle * 0.6;
                    let bend = format!("M{own} {middle}C{own} {low} {x} {middle} {x} {high}");
                    shape = shape.stroke_svg(&bend, LINE, LineCap::Round, of(lane));
                }
            }
            if row.from_above {
                shape = shape.line([own, 0.0], [own, middle], LINE, LineCap::Butt, of(row.lane));
            }
            if is_after && !row.from_above {
                shape = dotted(shape, own, [0.0, middle], accent);
            }
            let disc = |shape: Shape, radius: f32, color: Color| {
                let side = radius * 2.0;
                shape.rounded_rect([own - radius, middle - radius, side, side], radius, color)
            };
            let ink = of(row.lane);
            match node {
                // The ground around it keeps it apart from lines that pass close by.
                Node::Commit => disc(disc(shape, 5.5, sheet), 4.0, ink),
                Node::Merge => disc(disc(disc(shape, 5.5, sheet), 4.0, ink), 2.0, sheet),
                Node::Head => disc(disc(disc(shape, 7.0, accent), 5.4, sheet), 3.4, accent),
                Node::Uncommitted => {
                    let shape = dotted(shape, own, [middle, high], accent);
                    disc(disc(shape, 5.0, accent), 3.4, sheet)
                }
            }
        })
}

/// A dotted line down `x`. Rows are an even number of dots high, so it goes on in the next.
fn dotted(mut shape: Shape, x: f32, [from, to]: [f32; 2], color: Color) -> Shape {
    const STEP: f32 = 4.0;
    let mut y = (from / STEP).floor() * STEP;
    while y < to {
        let end = [x, (y + STEP / 2.0).min(to)];
        shape = shape.line([x, y], end, LINE, LineCap::Butt, color);
        y += STEP;
    }
    shape
}
