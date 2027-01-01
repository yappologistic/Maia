//! Outlines of a sign of which there is only a picture.
//!
//! The picture says how much of each dot the sign covers. Its edge is where that is one half,
//! which is found between the dots and not at one, so the outline is many times finer than the
//! picture. A picture of 400 dots to the size of the text is more than a sign on a button needs at
//! any scale.

use std::fmt::Write;

/// How much of the dots of a picture a sign covers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mask {
    /// Width and height.
    pub(crate) size: [u32; 2],
    /// One byte for each dot, rows from the top.
    pub(crate) cover: Vec<u8>,
    /// What comes to the middle of the square, in dots from the left and the top.
    pub(crate) middle: [f32; 2],
    /// The size of the text that the sign goes with, in dots.
    pub(crate) text: f32,
}

/// The side of the square of a sign, in sizes of the text it goes with. With this one the signs of
/// macOS are as large as those of Maia.
const SQUARE: f32 = 16.0 / 13.0;
/// The room a sign leaves at each side of its square at least, as a part of it.
const MARGIN: f32 = 0.02;
/// How far, in dots, the outline may be from where it was found: less than anybody sees, and it
/// leaves a tenth of the corners.
const OFF: f32 = 0.2;
/// From this on a dot is in the sign.
const HALF: u8 = 128;
/// The largest side of a picture, and the most corners of a sign.
const LARGEST: usize = 4096;
const MOST: usize = 20_000;

type Point = [f32; 2];

/// The outline of `mask` as the `d` of a path in a square of `side` units, `None` for an empty
/// picture. Holes go round the other way, so either rule for filling is right.
pub(crate) fn outline(mask: &Mask, side: f32) -> Option<String> {
    let loops: Vec<Vec<Point>> = loops(mask)?
        .iter()
        .map(|points| simpler(points))
        .filter(|points| points.len() > 2)
        .collect();
    let all = || loops.iter().flatten();
    if all().next().is_none() || all().count() > MOST {
        return None;
    }
    let from_middle = |point: &Point| [point[0] - mask.middle[0], point[1] - mask.middle[1]];
    let farthest = all()
        .flat_map(from_middle)
        .map(f32::abs)
        .fold(0.0, f32::max);
    // A wide one is made smaller, as macOS does where it has to go into a square.
    let room = side * (0.5 - MARGIN);
    let scale = (side / (mask.text * SQUARE)).min(room / farthest);
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let mut path = String::new();
    for points in &loops {
        for (at, point) in points.iter().enumerate() {
            let [x, y] = from_middle(point).map(|it| it * scale + side / 2.0);
            let letter = if at == 0 { 'M' } else { 'L' };
            // Writing to a string does not fail.
            let _ = write!(path, "{letter}{x:.1} {y:.1}");
        }
        path.push('Z');
    }
    Some(path)
}

/// The edges of what is covered, each a ring of points in dots.
fn loops(mask: &Mask) -> Option<Vec<Vec<Point>>> {
    let [wide, high] = mask.size.map(|side| usize::try_from(side).unwrap_or(0));
    if wide == 0 || high == 0 || wide.max(high) > LARGEST || mask.cover.len() != wide * high {
        return None;
    }
    // With a row and a column of nothing all around every ring is closed.
    let (columns, rows) = (wide + 2, high + 2);
    let cover = |x: usize, y: usize| {
        if x == 0 || y == 0 || x > wide || y > high {
            return 0;
        }
        mask.cover.get((y - 1) * wide + x - 1).copied().unwrap_or(0)
    };
    // The ring goes through the lines between neighbours of which one is in and one is out: number
    // 2n is the line from dot n to the right, 2n + 1 the one down. Each has one that follows.
    let across = |x: usize, y: usize| 2 * (y * columns + x);
    let down = |x: usize, y: usize| across(x, y) + 1;
    let mut next = vec![u32::MAX; 2 * columns * rows];
    for y in 0..rows - 1 {
        for x in 0..columns - 1 {
            let corners = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
            let is_in = corners.map(|(x, y)| cover(x, y) >= HALF);
            if is_in == [true; 4] || is_in == [false; 4] {
                continue;
            }
            let lines = [across(x, y), down(x + 1, y), across(x, y + 1), down(x, y)];
            // Clockwise from where it goes out to where it comes in again.
            for turns in 0..4 {
                let (mut is_in, mut lines) = (is_in, lines);
                is_in.rotate_left(turns);
                lines.rotate_left(turns);
                let ([this, after, third, last], [out, one, two, three]) = (is_in, lines);
                if !this || after {
                    continue;
                }
                let back = if third {
                    one
                } else if last {
                    two
                } else {
                    three
                };
                *next.get_mut(out)? = u32::try_from(back).ok()?;
            }
        }
    }
    let point = |line: usize| {
        let (x, y) = (line / 2 % columns, line / 2 / columns);
        let is_down = line % 2 == 1;
        let one = f32::from(cover(x, y));
        let other = f32::from(if is_down {
            cover(x, y + 1)
        } else {
            cover(x + 1, y)
        });
        let part = (127.5 - one) / (other - one);
        // The middle of the first dot of the picture is half a dot from its edge.
        let (x, y) = (x as f32 - 0.5, y as f32 - 0.5);
        if is_down {
            [x, y + part]
        } else {
            [x + part, y]
        }
    };
    let mut rings = Vec::new();
    for start in 0..next.len() {
        let mut ring = Vec::new();
        let mut line = start;
        // What was gone through is taken away, so this ends.
        while let Some(to) = next.get_mut(line).filter(|to| **to != u32::MAX) {
            let to = std::mem::replace(to, u32::MAX);
            ring.push(point(line));
            line = usize::try_from(to).ok()?;
        }
        if !ring.is_empty() {
            rings.push(ring);
        }
    }
    Some(rings)
}

/// The ring without the points that are nearly on the line between their neighbours.
fn simpler(ring: &[Point]) -> Vec<Point> {
    let Some(&first) = ring.first() else {
        return vec![];
    };
    let far = |from: Point| move |point: &Point| (point[0] - from[0]).hypot(point[1] - from[1]);
    let from_first = far(first);
    let Some((opposite, _)) = ring
        .iter()
        .enumerate()
        .max_by(|(_, one), (_, other)| from_first(one).total_cmp(&from_first(other)))
    else {
        return vec![];
    };
    let mut keeps = vec![false; ring.len() + 1];
    let at = |place: usize| ring.get(place).copied().unwrap_or(first);
    let mut parts = vec![(0, opposite), (opposite, ring.len())];
    while let Some((from, to)) = parts.pop() {
        if let Some(keep) = keeps.get_mut(from) {
            *keep = true;
        }
        let (a, b) = (at(from), at(to));
        let length = far(a)(&b);
        let off = |place: usize| {
            let point = at(place);
            if length < f32::EPSILON {
                return far(a)(&point);
            }
            let area = (b[0] - a[0]) * (point[1] - a[1]) - (b[1] - a[1]) * (point[0] - a[0]);
            area.abs() / length
        };
        let farthest = (from + 1..to).max_by(|one, other| off(*one).total_cmp(&off(*other)));
        if let Some(place) = farthest.filter(|place| off(*place) > OFF) {
            parts.push((from, place));
            parts.push((place, to));
        }
    }
    let kept = ring.iter().zip(keeps).filter(|(_, keep)| *keep);
    kept.map(|(point, _)| *point).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of what `is_in` says, each dot asked for in 64 places.
    fn drawn(side: u32, is_in: impl Fn(f32, f32) -> bool) -> Mask {
        let mut cover = Vec::new();
        for y in 0..side {
            for x in 0..side {
                let inside = (0..64)
                    .filter(|at| {
                        let part = |step: u32| (step as f32 + 0.5) / 8.0;
                        is_in(x as f32 + part(at % 8), y as f32 + part(at / 8))
                    })
                    .count();
                cover.push(u8::try_from(inside * 255 / 64).unwrap());
            }
        }
        Mask {
            size: [side; 2],
            cover,
            middle: [side as f32 / 2.0; 2],
            text: side as f32,
        }
    }

    fn area(ring: &[Point]) -> f32 {
        let pairs = ring.iter().zip(ring.iter().cycle().skip(1));
        pairs.map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f32>() / 2.0
    }

    #[test]
    fn a_ring_is_where_it_was_drawn_and_its_hole_goes_the_other_way() {
        let (outer, inner) = (40.3_f32, 25.7_f32);
        let far = |x: f32, y: f32| (x - 50.0).hypot(y - 50.0);
        let mask = drawn(100, |x, y| (inner..outer).contains(&far(x, y)));
        let rings: Vec<_> = loops(&mask).unwrap().iter().map(|it| simpler(it)).collect();
        assert_eq!(rings.len(), 2);
        for (ring, radius) in rings.iter().zip([outer, inner]) {
            for [x, y] in ring {
                assert!((far(*x, *y) - radius).abs() < 0.3, "{x} {y} of {radius}");
            }
            let whole = std::f32::consts::PI * radius * radius;
            assert!((area(ring).abs() - whole).abs() / whole < 0.01);
            assert!((8..80).contains(&ring.len()), "{}", ring.len());
        }
        assert!(area(&rings[0]) * area(&rings[1]) < 0.0);
    }

    #[test]
    fn a_square_keeps_its_corners_and_nothing_else() {
        let mask = drawn(20, |x, y| {
            (4.0..12.0).contains(&x) && (5.0..13.0).contains(&y)
        });
        let rings = loops(&mask).unwrap();
        assert_eq!(rings.len(), 1);
        // Each corner is cut by half a dot.
        let ring = simpler(&rings[0]);
        assert_eq!(ring.len(), 8);
        for [x, y] in ring {
            assert!((4.0..=12.0).contains(&x) && (5.0..=13.0).contains(&y));
        }
    }

    #[test]
    fn any_picture_gives_closed_rings_that_cover_what_it_does() {
        // Dots without any order, which touch at corners and at the edges of the picture.
        let mut seed = 7_u32;
        let mut any = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        for (wide, high) in [(1, 1), (2, 7), (16, 16), (31, 9)] {
            for _ in 0..50 {
                let cover: Vec<u8> = (0..wide * high).map(|_| any() / 128 * 255).collect();
                let filled = cover.iter().filter(|it| **it > 0).count();
                let mask = Mask {
                    size: [wide, high],
                    cover,
                    middle: [0.0; 2],
                    text: 10.0,
                };
                let rings = loops(&mask).unwrap();
                for ring in &rings {
                    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                        assert!((a[0] - b[0]).hypot(a[1] - b[1]) <= 1.5, "it is broken");
                    }
                }
                let all: f32 = rings.iter().map(|ring| area(ring)).sum();
                let corners = rings.iter().map(Vec::len).sum::<usize>() as f32;
                assert!((all.abs() - filled as f32).abs() <= corners / 8.0 + 0.01);
            }
        }
    }

    #[test]
    fn a_sign_is_in_the_middle_of_its_square_and_a_wide_one_fits() {
        let numbers = |path: &str| -> Vec<f32> {
            path.split(|letter: char| !letter.is_ascii_digit() && !"-.".contains(letter))
                .filter(|it| !it.is_empty())
                .map(|it| it.parse().unwrap())
                .collect()
        };
        let mut mask = drawn(100, |x, y| {
            (20.0..60.0).contains(&x) && (30.0..70.0).contains(&y)
        });
        mask.middle = [40.0, 50.0];
        let all = numbers(&outline(&mask, 1000.0).unwrap());
        // 40 of 100 dots, in a square of 16 to 13.
        let (low, high) = (500.0 - 162.5, 500.0 + 162.5);
        for number in &all {
            assert!((low - 0.1..=high + 0.1).contains(number), "{number}");
        }
        assert!(all.iter().any(|it| (it - low).abs() < 0.2));
        // The same beside text of a tenth of the size.
        mask.text = 10.0;
        let all = numbers(&outline(&mask, 1000.0).unwrap());
        assert!(all.iter().all(|it| (19.9..=980.1).contains(it)));
        assert!(all.iter().any(|it| (it - 20.0).abs() < 0.2));
    }

    #[test]
    fn nothing_and_nonsense_have_no_outline() {
        let mut mask = drawn(10, |_, _| false);
        assert_eq!(outline(&mask, 1000.0), None);
        mask.cover = vec![255; 7];
        assert_eq!(outline(&mask, 1000.0), None);
        mask.size = [0, 10];
        assert_eq!(outline(&mask, 1000.0), None);
        let mut mask = drawn(10, |_, _| true);
        mask.text = 0.0;
        assert!(outline(&mask, 1000.0).is_some_and(|path| !path.contains("inf")));
        mask.middle = [f32::NAN; 2];
        assert_eq!(outline(&mask, 1000.0), None);
    }
}
