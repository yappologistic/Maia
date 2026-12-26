//! Choosing the part of a picture that is kept, by drags over it.

/// A part of a picture, in fractions of the picture as it is shown, upright.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    /// Its left edge, from 0 to 1.
    pub left: f32,
    /// Its top edge.
    pub top: f32,
    /// Its right edge.
    pub right: f32,
    /// Its bottom edge.
    pub bottom: f32,
}

impl Area {
    fn between([ax, ay]: [f32; 2], [bx, by]: [f32; 2]) -> Self {
        Self {
            left: ax.min(bx),
            top: ay.min(by),
            right: ax.max(bx),
            bottom: ay.max(by),
        }
    }

    /// In whole pixels of a picture of this size: left, top, width, height. `None` when it is
    /// less than one.
    pub fn pixels(self, [width, height]: [u32; 2]) -> Option<[u32; 4]> {
        let at = |part: f32, side: u32| {
            (f64::from(part.clamp(0.0, 1.0)) * f64::from(side)).round() as u32
        };
        let (left, right) = (at(self.left, width), at(self.right, width));
        let (top, bottom) = (at(self.top, height), at(self.bottom, height));
        let area = [
            left,
            top,
            right.checked_sub(left)?,
            bottom.checked_sub(top)?,
        ];
        (area[2] > 0 && area[3] > 0).then_some(area)
    }
}

/// What a drag takes hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// Nothing: it draws a new area.
    New,
    /// All of the area.
    Move,
    /// Its edges: `-1` for the left or top one, `1` for the right or bottom one, `0` for
    /// neither.
    Edges(i8, i8),
}

/// The part being chosen. Points are where the pointer is in the picture, in fractions of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Crop {
    area: Option<Area>,
    /// What is dragged, from where, and the area as it was then.
    drag: Option<(Grip, [f32; 2], Area)>,
}

/// How near an edge, in points on the screen, a drag takes hold of it.
const NEAR: f32 = 8.0;
/// An area narrower than this, in points on the screen, was a click.
const LEAST: f32 = 4.0;

impl Crop {
    /// What is chosen so far.
    pub fn area(&self) -> Option<Area> {
        self.area
    }

    /// What a drag from `at` would take hold of, for a picture shown at the size `shown`.
    pub fn grip(&self, at: [f32; 2], shown: [f32; 2]) -> Grip {
        let Some(area) = self.area else {
            return Grip::New;
        };
        let near = |edge: f32, at: f32, side: f32| ((at - edge) * side).abs() < NEAR;
        let inside = |from: f32, to: f32, at: f32, side: f32| {
            (at - from) * side > -NEAR && (to - at) * side > -NEAR
        };
        let [x, y] = at;
        let [width, height] = shown;
        if !inside(area.left, area.right, x, width) || !inside(area.top, area.bottom, y, height) {
            return Grip::New;
        }
        let edge = |from: f32, to: f32, at: f32, side: f32| {
            if near(from, at, side) {
                -1
            } else {
                i8::from(near(to, at, side))
            }
        };
        match (
            edge(area.left, area.right, x, width),
            edge(area.top, area.bottom, y, height),
        ) {
            (0, 0) => Grip::Move,
            (across, down) => Grip::Edges(across, down),
        }
    }

    /// The button went down at `at`.
    pub fn begin(&mut self, at: [f32; 2], shown: [f32; 2]) {
        let grip = self.grip(at, shown);
        let at = within(at);
        let area = self.area.unwrap_or(Area::between(at, at));
        self.drag = Some((grip, at, area));
    }

    /// The pointer moved to `to` with the button down.
    pub fn drag(&mut self, to: [f32; 2]) {
        let Some((grip, from, was)) = self.drag else {
            return;
        };
        let to = within(to);
        self.area = Some(match grip {
            Grip::New => Area::between(from, to),
            Grip::Move => {
                let across = (to[0] - from[0]).max(-was.left).min(1.0 - was.right);
                let down = (to[1] - from[1]).max(-was.top).min(1.0 - was.bottom);
                Area {
                    left: was.left + across,
                    top: was.top + down,
                    right: was.right + across,
                    bottom: was.bottom + down,
                }
            }
            Grip::Edges(across, down) => {
                let edge = |which: i8, from: f32, until: f32, to: f32| match which {
                    -1 => (to, until),
                    1 => (from, to),
                    _ => (from, until),
                };
                let (left, right) = edge(across, was.left, was.right, to[0]);
                let (top, bottom) = edge(down, was.top, was.bottom, to[1]);
                Area::between([left, top], [right, bottom])
            }
        });
    }

    /// The button went up. A click chooses nothing.
    pub fn end(&mut self, [width, height]: [f32; 2]) {
        self.drag = None;
        self.area = self.area.filter(|area| {
            (area.right - area.left) * width >= LEAST && (area.bottom - area.top) * height >= LEAST
        });
    }

    /// The line below a picture of the size `size`: "640 × 480  ·  Enter to crop".
    pub fn hint(&self, size: [u32; 2]) -> String {
        match self.area.and_then(|area| area.pixels(size)) {
            Some([_, _, width, height]) => format!("{width} × {height}  ·  Enter to crop"),
            None => "Drag over the part to keep".to_owned(),
        }
    }
}

fn within(at: [f32; 2]) -> [f32; 2] {
    // A picture shown without a size divides by zero.
    at.map(|at| if at.is_nan() { 0.0 } else { at.clamp(0.0, 1.0) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOWN: [f32; 2] = [400.0, 200.0];

    fn drag(crop: &mut Crop, from: [f32; 2], to: [f32; 2]) -> Option<[f32; 4]> {
        crop.begin(from, SHOWN);
        crop.drag(to);
        crop.end(SHOWN);
        let area = crop.area()?;
        Some([area.left, area.top, area.right, area.bottom])
    }

    #[test]
    fn an_area_is_drawn_moved_and_pulled_at() {
        let mut crop = Crop::default();
        assert_eq!(crop.hint([800, 400]), "Drag over the part to keep");
        assert_eq!(
            drag(&mut crop, [0.75, 0.75], [0.25, 0.25]),
            Some([0.25, 0.25, 0.75, 0.75])
        );
        assert_eq!(crop.hint([800, 400]), "400 × 200  ·  Enter to crop");
        assert_eq!(crop.grip([0.5, 0.5], SHOWN), Grip::Move);
        assert_eq!(crop.grip([0.26, 0.5], SHOWN), Grip::Edges(-1, 0));
        assert_eq!(crop.grip([0.74, 0.76], SHOWN), Grip::Edges(1, 1));
        assert_eq!(crop.grip([0.1, 0.5], SHOWN), Grip::New);
        // It stops at the picture's own edge, and keeps its size.
        assert_eq!(
            drag(&mut crop, [0.5, 0.5], [1.0, 0.25]),
            Some([0.5, 0.0, 1.0, 0.5])
        );
        assert_eq!(
            drag(&mut crop, [0.5, 0.5], [0.25, 9.0]),
            Some([0.25, 0.0, 1.0, 1.0])
        );
        // An edge pulled past the other one.
        assert_eq!(
            drag(&mut crop, [0.25, 0.5], [2.0, 0.0]),
            None,
            "nothing is left"
        );
        assert_eq!(
            drag(&mut crop, [0.5, 0.5], [0.505, 0.9]),
            None,
            "a sliver was a click"
        );
        assert_eq!(
            drag(&mut crop, [f32::NAN, 0.0], [1.0, 1.0]),
            Some([0.0, 0.0, 1.0, 1.0])
        );
    }

    #[test]
    fn an_area_is_whole_pixels() {
        let area = Area::between([0.25, 0.0], [0.75, 0.5]);
        assert_eq!(area.pixels([20, 40]), Some([5, 0, 10, 20]));
        assert_eq!(
            Area::between([0.5, 0.5], [0.51, 0.9]).pixels([20, 40]),
            None
        );
        let odd = Area {
            left: 0.9,
            top: f32::NAN,
            right: 0.1,
            bottom: 7.0,
        };
        assert_eq!(odd.pixels([20, 40]), None);
    }
}
