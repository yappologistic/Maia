//! The manner of Windows 11: where it can be had, and what belongs to it.
//!
//! It is one switch in Options. Turning it on chooses a theme, a ground for the window, the
//! icons, the fonts and the signs of the system, and remembers what was there; see
//! [`Settings::set_windows_style`]. The shapes are drawn by the shared parts, which ask the look.

use maia_base::can;
use maia_config::Settings;
use maia_desktop::appearance::Appearance;
use maia_theme::{Colors, OF_WINDOWS, Theme};
use maia_ui::Style;

/// Maia's own themes of the strongest contrast, the light one and the dark one.
const STRONGEST: (&str, &str) = ("HighContrastLight", "HighContrastDark");

/// What of the desktop's own choices the look follows besides light and dark.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Told {
    /// The accent colour, each part from 0 to 1.
    accent: Option<[f32; 3]>,
    /// Whether the strongest contrast is wanted, which has a way of its own.
    strong: bool,
}

impl Told {
    pub fn of(now: &Appearance) -> Self {
        Self {
            accent: now.accent,
            strong: now.high_contrast,
        }
    }

    /// `theme` in the accent of the desktop, when it is one that takes it. Who has the strongest
    /// contrast of the desktop on gets Maia's own theme for that in its place.
    pub fn dress(self, theme: &Theme) -> Theme {
        if self.strong && theme.takes_accent() {
            let strongest = if theme.is_dark() {
                STRONGEST.1
            } else {
                STRONGEST.0
            };
            return maia_theme::by_id(strongest).clone();
        }
        theme.with_accent(self.accent)
    }

    /// The style that the parts have with `settings` in these `colors`.
    pub fn style(self, settings: &Settings, colors: &Colors) -> Style {
        if settings.windows_style && is_had() && !colors.strong && !self.strong {
            Style::Windows
        } else {
            Style::Own
        }
    }
}

/// Whether this system has such a look, for Maia to take on.
pub fn is_had() -> bool {
    can::OWN_LOOK || is_played()
}

/// Turns it on or off in `settings`: the switch in Options.
pub fn turn(settings: &mut Settings, on: bool) {
    let (light, dark) = OF_WINDOWS;
    let is_dark = maia_theme::by_id(&settings.theme).is_dark();
    settings.set_windows_style(on, if is_dark { dark } else { light });
}

/// Whether a test or a picture plays a system that has it. No release does.
#[cfg(not(any(test, feature = "pictures")))]
const fn is_played() -> bool {
    false
}

#[cfg(any(test, feature = "pictures"))]
use played::is_played;
#[cfg(any(test, feature = "pictures"))]
pub use played::play;

#[cfg(any(test, feature = "pictures"))]
mod played {
    use std::cell::Cell;

    thread_local! {
        static PLAYED: Cell<bool> = const { Cell::new(false) };
    }

    pub(super) fn is_played() -> bool {
        PLAYED.get()
    }

    /// Has the thread that draws take this system for one with such a look, or no longer.
    pub fn play(on: bool) {
        PLAYED.set(on);
    }
}
