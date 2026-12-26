//! Where the window is, and where one opens on the screens there are.

use maia_config::session::{Layout, Session};
use rune::{Display, NativeDisplayId, WindowPlacement};

use crate::app::App;
use crate::{LEAST, SIZE};

#[cfg(test)]
mod tests;

/// The room that a window leaves around it when it has to be made smaller than it wants to be, in
/// points.
const AROUND: f64 = 24.0;
/// How far a window may reach over the edge and still be all there, in points: around one that
/// fills half a screen, some systems have a border that nobody sees.
const OVER: f64 = 12.0;

/// Where the window is, in points.
#[derive(Clone, Copy, Debug, Default)]
pub struct Placed {
    size: Option<[f32; 2]>,
    position: Option<[f32; 2]>,
    scale: Option<f32>,
    maximized: bool,
}

/// Whether these are points of a screen.
fn is_sound(points: [f32; 2]) -> bool {
    points.iter().all(|at| at.abs() < 20_000.0)
}

impl Placed {
    /// Where the last window was.
    pub fn of(session: &Session) -> Self {
        let layout = session.layout.as_ref();
        layout.map_or_else(Self::default, Self::of_layout)
    }

    /// Where the window of `layout` was.
    pub fn of_layout(layout: &Layout) -> Self {
        Self {
            size: layout.window_size,
            position: layout.window_position,
            scale: layout.window_scale,
            maximized: layout.maximized,
        }
    }

    /// How large it was, in points, when that makes sense.
    pub fn size(&self) -> Option<(f32, f32)> {
        let [wide, high] = self.size.filter(|points| is_sound(*points))?;
        Some((wide, high)).filter(|(wide, high)| wide.min(*high) >= 1.0)
    }

    /// What makes a window as large as this: whether it has to be maximized, or no longer, and
    /// its size otherwise. A layout that was kept without a size says nothing of either.
    pub fn asks(&self, is_maximized: bool) -> (bool, Option<(f32, f32)>) {
        let size = self.size();
        let turns = size.is_some() && is_maximized != self.maximized;
        (turns, size.filter(|_| !self.maximized))
    }

    /// As large as `layout` says, when it does, and still where it is.
    pub fn take_size(&mut self, layout: &Layout) {
        if layout.window_size.is_some() {
            self.size = layout.window_size;
            self.maximized = layout.maximized;
        }
    }

    /// Writes into `layout` how large it is, but not where: that is for the person to say.
    pub fn note_size(&self, layout: &mut Layout) {
        layout.window_size = self.size;
        layout.maximized = self.maximized;
    }

    /// Writes it into `layout`.
    pub fn note(&self, layout: &mut Layout) {
        self.note_size(layout);
        layout.window_position = self.position;
        layout.window_scale = self.scale;
    }

    /// Whether `layout` says the same.
    pub fn is(&self, layout: &Layout) -> bool {
        layout.window_size == self.size
            && layout.window_position == self.position
            && layout.window_scale == self.scale
            && layout.maximized == self.maximized
    }

    /// Where a window opens: where it was, as far as all of it can be reached there, and else in
    /// the middle of a screen. Without `screens` the desktop finds the place, and `None` leaves
    /// the size to it too.
    pub fn opening(&self, screens: &[Screen]) -> Option<WindowPlacement> {
        let size = self
            .size()
            .map(|(wide, high)| (wide.max(LEAST.0), high.max(LEAST.1)));
        let first = screens.iter().find(|screen| screen.first);
        let Some(first) = first.or(screens.first()) else {
            let (wide, high) = size?;
            return Some(self.placement([(0.0, wide.into()), (0.0, high.into())], 1.0));
        };
        let was = self.corner().zip(size);
        let was = was.and_then(|(at, size)| Some((self.under(screens, at, size)?, at)));
        let (screen, x, y) = was.map_or((first, None, None), |(on, (x, y))| (on, Some(x), Some(y)));
        let (wide, high) = size.unwrap_or(SIZE);
        let spans = [
            screen.wide.fit(x, wide, screen.scale),
            screen.high.fit(y, high, screen.scale),
        ];
        Some(self.placement(spans, screen.scale))
    }

    /// What the window takes: where it begins and how long it is on both axes, in pixels.
    #[expect(clippy::cast_possible_truncation, reason = "no screen is that large")]
    #[expect(clippy::cast_sign_loss, reason = "a size is not below zero")]
    fn placement(&self, [x, y]: [(f64, f64); 2], scale: f64) -> WindowPlacement {
        WindowPlacement {
            position: (x.0.round() as i32, y.0.round() as i32),
            content_size: (x.1.round() as u32, y.1.round() as u32),
            scale,
            maximized: self.maximized,
            ..WindowPlacement::default()
        }
    }

    /// The upper left corner of the window, in pixels.
    fn corner(&self) -> Option<(f64, f64)> {
        let [x, y] = self.position.filter(|points| is_sound(*points))?;
        Some((f64::from(x) * self.pixels(), f64::from(y) * self.pixels()))
    }

    /// The one of `screens` that most of a window of `size` with its corner `at` is on.
    fn under<'a>(
        &self,
        screens: &'a [Screen],
        (x, y): (f64, f64),
        (wide, high): (f32, f32),
    ) -> Option<&'a Screen> {
        let long = |points: f32| f64::from(points) * self.pixels();
        let shown = |on: &Screen| on.wide.shown(x, long(wide)) * on.high.shown(y, long(high));
        let most = screens
            .iter()
            .max_by(|one, other| shown(one).total_cmp(&shown(other)))?;
        (shown(most) > 0.0).then_some(most)
    }

    /// The pixels in a point of the screen that the window was on.
    fn pixels(&self) -> f64 {
        let sound = self.scale.filter(|scale| (0.25..=8.0).contains(scale));
        sound.map_or(1.0, f64::from)
    }
}

/// A screen, as far as windows can use it: without a taskbar, a menu bar or a Dock.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    wide: Side,
    high: Side,
    /// The pixels in a point.
    scale: f64,
    /// Whether it is the one that windows open on.
    first: bool,
}

impl Screen {
    /// What `display` leaves to windows. `None` where the desktop places every window by itself,
    /// and tells of its screens only roughly.
    pub fn of(display: &Display) -> Option<Self> {
        if matches!(display.native_id(), Some(NativeDisplayId::Wayland(_))) {
            return None;
        }
        let ((x, y), (wide, high)) = display.work_area();
        let side = |from: i32, long: u32| Side {
            from: from.into(),
            long: long.into(),
        };
        Some(Self {
            wide: side(x, wide),
            high: side(y, high),
            scale: display.scale,
            first: display.primary,
        })
    }
}

/// One side of a screen: where it begins and how long it is, in pixels.
#[derive(Clone, Copy, Debug)]
struct Side {
    from: f64,
    long: f64,
}

impl Side {
    /// How much is on the screen of what begins at `at` and is `long`.
    fn shown(&self, at: f64, long: f64) -> f64 {
        let end = (at + long).min(self.from + self.long);
        (end - at.max(self.from)).max(0.0)
    }

    /// Where a window that is `points` long begins, and how long it is, in pixels: at `at` when
    /// all of it is on the screen there, and otherwise as near to it as it can be. What is not
    /// placed yet, or too long, goes to the middle with some room on both sides.
    fn fit(&self, at: Option<f64>, points: f32, scale: f64) -> (f64, f64) {
        let long = f64::from(points) * scale;
        let (end, over) = (self.from + self.long, OVER * scale);
        match at {
            Some(at) if at >= self.from - over && at + long <= end + over => (at, long),
            Some(at) if long <= self.long => (at.clamp(self.from, end - long), long),
            _ => {
                let long = long.min(self.long - 2.0 * AROUND * scale);
                (self.from + (self.long - long) / 2.0, long)
            }
        }
    }
}

impl App {
    /// The window was moved or made another size.
    #[expect(clippy::cast_possible_truncation, reason = "no screen is that large")]
    pub fn placed_at(&mut self, at: &WindowPlacement) {
        self.placed.maximized = at.maximized;
        self.placed.scale = Some(at.scale as f32);
        // Closed while it filled the screen, it opens at the size it had before.
        if at.maximized || at.minimized || at.full_screen {
            return;
        }
        let points = |pixels: f64| (pixels / at.scale) as f32;
        let (wide, high) = at.content_size;
        self.placed.size = Some([points(wide.into()), points(high.into())]);
        let (x, y) = at.position;
        self.placed.position = Some([points(x.into()), points(y.into())]);
    }
}
