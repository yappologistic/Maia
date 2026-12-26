//! Writes down what is to be there the next time.

use maia_config::session::{Layout, Session};
use rune::WindowPlacement;

use crate::app::App;

mod left;
mod shared;

use left::Left;
pub(crate) use left::tab;
pub use shared::Files;

/// What has changed and is not written yet.
#[derive(Debug)]
pub struct Keep {
    files: shared::Keep,
    left: Left,
}

impl Keep {
    /// `files` and `session` are what was read just now. `leaves` when this window is how the
    /// person leaves things, and not one opened for some folder.
    pub fn new(files: Files, session: Session, leaves: bool) -> Self {
        Self {
            files: shared::Keep::new(files),
            left: Left::new(session, leaves),
        }
    }

    /// Settings that nothing on screen depends on have changed.
    pub fn settings(&mut self) {
        self.files.settings();
    }

    /// The window goes without a trace: the next one opens as if it had not been there.
    pub fn leave_nothing(&mut self) {
        self.left = Left::new(Session::default(), false);
    }
}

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
    fn note(&self, layout: &mut Layout) {
        self.note_size(layout);
        layout.window_position = self.position;
        layout.window_scale = self.scale;
    }

    /// Whether `layout` says the same.
    fn is(&self, layout: &Layout) -> bool {
        layout.window_size == self.size
            && layout.window_position == self.position
            && layout.window_scale == self.scale
            && layout.maximized == self.maximized
    }

    /// The same as the window takes it when it opens; `None` when nothing sound is known.
    #[expect(clippy::cast_possible_truncation, reason = "no screen is that large")]
    #[expect(clippy::cast_sign_loss, reason = "a size is not below zero")]
    pub fn placement(&self, least: (f32, f32)) -> Option<WindowPlacement> {
        let scale = self.scale.filter(|scale| (0.25..=8.0).contains(scale));
        let scale = scale.unwrap_or(1.0);
        let [wide, high] = self.size.filter(|points| is_sound(*points))?;
        let [x, y] = self.position.filter(|points| is_sound(*points))?;
        let pixels = |points: f32| (points * scale).round();
        Some(WindowPlacement {
            position: (pixels(x) as i32, pixels(y) as i32),
            content_size: (
                pixels(wide.max(least.0)) as u32,
                pixels(high.max(least.1)) as u32,
            ),
            scale: scale.into(),
            maximized: self.maximized,
            ..WindowPlacement::default()
        })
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

    /// The settings have changed: they are written soon.
    pub fn keep_settings(&mut self) {
        self.keep.files.settings();
        self.settings_changed();
    }

    /// Bookmarks or something else that is remembered has changed.
    pub fn keep_saved(&mut self) {
        self.keep.files.saved();
    }

    /// Writes what has changed, and takes in what other windows wrote. Whether something is
    /// different by that, and when to ask again.
    pub fn poll_keep(&mut self, now: f64) -> (bool, Option<f64>) {
        let changed = self.poll_written();
        let due = self.write_files(now);
        let left = self.write_left(now);
        (changed, due.into_iter().chain(left).reduce(f64::min))
    }

    /// The window goes: everything is written before it does.
    pub fn finish(&mut self) {
        self.keep_workspace();
        self.finish_files();
        self.jobs.finish();
        if let Some(picking) = &mut self.picking {
            // One window that asked for a file is not how the person left things.
            return picking.tell();
        }
        self.finish_left();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_opens_where_it_was() {
        let placed = Placed {
            size: Some([900.0, 100.0]),
            position: Some([-40.0, 20.0]),
            scale: Some(2.0),
            maximized: true,
        };
        let at = placed.placement((420.0, 320.0)).unwrap();
        assert_eq!(at.position, (-80, 40));
        assert_eq!(at.content_size, (1800, 640), "not smaller than one can be");
        assert!(at.maximized);
    }

    #[test]
    fn numbers_that_make_no_sense_are_left_alone() {
        for (size, x) in [(f32::NAN, 0.0), (1e9, 0.0), (900.0, f32::INFINITY)] {
            let placed = Placed {
                size: Some([size, 700.0]),
                position: Some([x, 0.0]),
                ..Placed::default()
            };
            assert_eq!(placed.placement((420.0, 320.0)), None);
        }
        assert_eq!(Placed::default().placement((420.0, 320.0)), None);
    }
}
