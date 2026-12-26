//! How a picture lies in the place it is looked at in: its zoom, and how far it is moved.
//!
//! Lengths are in points of the interface; a picture's own size is in its pixels.

/// The place a picture is looked at in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Width and height, in points.
    pub size: [f32; 2],
    /// Pixels of the screen for each point.
    pub pixel_ratio: f32,
}

/// A picture as whoever made it left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Original {
    /// Its pixels across and down.
    pub size: [u32; 2],
    /// It is a drawing, which can be drawn larger and loses nothing.
    pub is_drawing: bool,
}

/// How large a picture is that is not zoomed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// All of it is seen. A drawing is as large as that goes, and anything else never larger
    /// than a point for each of its pixels.
    #[default]
    Inside,
    /// It fills the place, and what is too much is not seen.
    Fill,
    /// One pixel of it for one of the screen.
    Actual,
}

/// Beyond this a thumbnail is no larger: no texture is.
const LARGEST_SIDE: f32 = 4096.0;

impl Place {
    /// Points for each pixel of the picture.
    pub fn scale(&self, Original { size, is_drawing }: Original, fit: Fit) -> f32 {
        let across = self.size[0] / size[0].max(1) as f32;
        let down = self.size[1] / size[1].max(1) as f32;
        let scale = match fit {
            Fit::Inside if is_drawing => across.min(down),
            Fit::Inside => across.min(down).min(1.0),
            Fit::Fill => across.max(down),
            Fit::Actual => 1.0 / self.pixel_ratio,
        };
        scale.max(1e-4)
    }

    /// The larger side in pixels that a picture is wanted in at this zoom.
    pub fn pixels(&self, zoom: f32) -> f32 {
        let side = self.size[0].max(self.size[1]) * self.pixel_ratio;
        (side * zoom.max(1.0)).min(LARGEST_SIDE)
    }
}

/// The zoom, 1 being the size a picture has without, and how far its middle is moved from the
/// middle of its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// How large, 1 being as it fits.
    pub zoom: f32,
    /// How far to the right and down, in points.
    pub offset: [f32; 2],
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            offset: [0.0; 2],
        }
    }
}

impl Camera {
    /// Zooms by `factor`, never past `least` or `most`. What is at `point`, counted from the
    /// middle of the place, stays where it is.
    pub fn zoom_around(&mut self, factor: f32, point: [f32; 2], [least, most]: [f32; 2]) {
        let zoom = (self.zoom * factor).clamp(least, most.max(least));
        let grown = zoom / self.zoom;
        let keep = |offset: f32, point: f32| point - (point - offset) * grown;
        self.offset = [
            keep(self.offset[0], point[0]),
            keep(self.offset[1], point[1]),
        ];
        self.zoom = zoom;
    }

    /// Moves the picture.
    pub fn drag(&mut self, by: [f32; 2]) {
        self.offset = [self.offset[0] + by[0], self.offset[1] + by[1]];
    }

    /// Moves it back as far as there is picture to see: one that is `shown` large, in points.
    pub fn stay_inside(&mut self, place: &Place, shown: [f32; 2]) {
        let hold = |offset: f32, place: f32, shown: f32| {
            let room = ((shown - place) / 2.0).max(0.0);
            offset.clamp(-room, room)
        };
        self.offset = [
            hold(self.offset[0], place.size[0], shown[0]),
            hold(self.offset[1], place.size[1], shown[1]),
        ];
    }
}

/// By what a turn of the wheel zooms, given how far it scrolled in points.
pub fn wheel_factor(scrolled: f32) -> f32 {
    (scrolled / 300.0).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Place = Place {
        size: [1000.0, 500.0],
        pixel_ratio: 2.0,
    };

    #[test]
    fn pictures_fit_their_place() {
        let scale = |size, fit| {
            let photo = Original {
                size,
                is_drawing: false,
            };
            PLACE.scale(photo, fit)
        };
        assert_eq!(scale([4000, 1000], Fit::Inside), 0.25, "by its width");
        assert_eq!(scale([1000, 2000], Fit::Inside), 0.25, "by its height");
        assert_eq!(
            scale([40, 30], Fit::Inside),
            1.0,
            "a small one does not grow"
        );
        let drawing = Original {
            size: [100, 100],
            is_drawing: true,
        };
        assert_eq!(PLACE.scale(drawing, Fit::Inside), 5.0, "a drawing does");
        assert_eq!(scale([100, 100], Fit::Fill), 10.0);
        assert_eq!(scale([4000, 1000], Fit::Actual), 0.5);
        assert_eq!(
            [0.5, 1.5, 9.0].map(|zoom| PLACE.pixels(zoom)),
            [2000.0, 3000.0, 4096.0]
        );
    }

    #[test]
    fn what_is_under_the_pointer_stays_there() {
        let mut camera = Camera::default();
        let point = [100.0, -40.0];
        // The pixel of the picture that is under the pointer, before and after.
        let under =
            |camera: &Camera| [0, 1].map(|axis| (point[axis] - camera.offset[axis]) / camera.zoom);
        camera.drag([7.0, 3.0]);
        let before = under(&camera);
        camera.zoom_around(2.5, point, [0.1, 16.0]);
        assert_eq!(camera.zoom, 2.5);
        for (before, after) in before.iter().zip(under(&camera)) {
            assert!((before - after).abs() < 1e-3);
        }
        camera.zoom_around(100.0, [0.0; 2], [0.1, 16.0]);
        assert_eq!(camera.zoom, 16.0);
        camera.zoom_around(1e-9, [0.0; 2], [0.1, 16.0]);
        assert_eq!(camera.zoom, 0.1);
    }

    #[test]
    fn a_picture_is_moved_no_further_than_its_edge() {
        let mut camera = Camera::default();
        camera.drag([500.0, -500.0]);
        camera.stay_inside(&PLACE, [1200.0, 400.0]);
        assert_eq!(camera.offset, [100.0, 0.0]);
    }
}
