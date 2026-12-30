//! The dots of the screen, for parts that have to meet. Rune puts the edges of each element on whole
//! dots and makes a line whole dots thick, each for itself. Where a point is not a whole number of
//! dots, two parts that touch in points can so be a dot apart. What is measured in dots is not.

/// How many dots of the screen a point of the window has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dots(f32);

impl Dots {
    /// Of a window with `density` dots to a point, everything counted by which it is enlarged.
    pub fn new(density: f32) -> Self {
        let is_usual = density.is_finite() && density > 0.0;
        Self(if is_usual { density } else { 1.0 })
    }

    /// The dot that `points` from the edge of the window falls on.
    pub fn at(self, points: f32) -> f32 {
        (points * self.0).round()
    }

    /// How many dots thick Rune draws a line of one point.
    pub fn line(self) -> f32 {
        // Within what it takes for whole, as Rune does.
        (self.0 + 1.0 / 64.0).floor().max(1.0)
    }

    /// `dots` in points.
    pub fn points(self, dots: f32) -> f32 {
        dots / self.0
    }
}
