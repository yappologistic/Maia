//! What the window lies on: the colour of the theme, or that over a material of the system.
//!
//! The setting says what Rune is asked for. Whether anything is let through is decided apart from
//! that, for every frame: the system may not have the material, or take it away at any moment. The
//! window is then filled as if nothing had been asked for.

use std::cell::Cell;
use std::rc::Rc;

use maia_base::{Wake, can};
use maia_config::Settings;
use maia_config::settings::WindowGround;
use maia_desktop::appearance::Watch;
use maia_theme::Behind;
use rune::{Color, ColorScheme, Tx, WindowBackdrop};

use crate::app::App;

/// How the ground of the window is.
pub struct Ground {
    /// What Rune was asked for last.
    asked: WindowBackdrop,
    /// The scheme the material was asked to be in.
    scheme: ColorScheme,
    /// Whether there was a material behind the window at the last frame.
    there: Cell<bool>,
    /// Whether the colours are those for a window that lets it through.
    through: bool,
    /// Whether the window has the keyboard.
    front: bool,
    /// Whether a picture shows it behind another, whatever the window it is drawn in says.
    #[cfg(any(test, feature = "pictures"))]
    pub posed_behind: bool,
    /// Whether the system rounds the window as one with a toolbar.
    round: bool,
    /// How many points at the top of the window the system covers now.
    covered: f32,
    /// The same as a test says it.
    #[cfg(test)]
    pub posed_cover: f32,
}

impl Default for Ground {
    fn default() -> Self {
        Self {
            asked: WindowBackdrop::None,
            scheme: ColorScheme::System,
            there: Cell::new(false),
            through: false,
            front: true,
            #[cfg(any(test, feature = "pictures"))]
            posed_behind: false,
            round: false,
            covered: 0.0,
            #[cfg(test)]
            posed_cover: 0.0,
        }
    }
}

/// The material for `ground`, where this system has it.
fn material(ground: WindowGround) -> WindowBackdrop {
    match ground {
        WindowGround::Mica if can::MATERIALS => WindowBackdrop::Mica,
        WindowGround::MicaAlt if can::MATERIALS => WindowBackdrop::MicaAlt,
        WindowGround::Acrylic if can::MATERIALS => WindowBackdrop::Acrylic,
        WindowGround::Blur if can::BLUR => WindowBackdrop::Blur,
        _ => WindowBackdrop::None,
    }
}

impl Ground {
    /// What is behind the window with `settings`, when something is let through now.
    pub fn behind(&self, settings: &Settings) -> Option<(Behind, f32)> {
        let behind = match self.asked {
            WindowBackdrop::Blur => Behind::Desktop,
            _ => Behind::Material,
        };
        self.through.then_some((behind, settings.window_colour))
    }

    /// Whether the window has the keyboard.
    pub fn is_in_front(&self) -> bool {
        self.front
    }

    /// How many points at the top of the window the system covers while that fills the screen.
    pub fn covered(&self) -> f32 {
        self.covered
    }

    /// Whether a material was chosen and there is none.
    pub fn is_refused(&self) -> bool {
        self.asked.is_active() && !self.through
    }
}

impl App {
    /// What a window has to be opened with. It is then not made anew once it is there.
    pub fn first_ground(&mut self) -> Option<WindowBackdrop> {
        self.ground.asked = material(self.settings.window_ground);
        Some(self.ground.asked).filter(|asked| asked.is_active())
    }

    /// What the window is filled with while `there` is behind it. Asked by the view, which alone
    /// is told what the system has granted.
    pub fn ground(&self, there: WindowBackdrop, wake: &Wake) -> Color {
        let c = &self.look.colors;
        if self.look.is_mac() {
            // The lists reach below the sidebar, which floats over them.
            return c.sheet;
        }
        if self.ground.there.replace(there.is_active()) != there.is_active() {
            wake.wake();
        }
        // Windows draws its materials as one plain grey behind a window without the keyboard.
        let is_drawn = there == WindowBackdrop::Blur || there.is_active() && self.ground.front;
        if is_drawn { c.ground } else { c.desk }
    }

    /// The window has the keyboard, or lost it.
    pub fn in_front(&mut self, front: bool) {
        #[cfg(any(test, feature = "pictures"))]
        let front = front && !self.ground.posed_behind;
        let is_new = std::mem::replace(&mut self.ground.front, front) != front;
        if is_new && self.look.is_mac() {
            self.look = Rc::new(self.dressed(self.theme()));
        }
    }

    /// The ink of the name of what the window shows, and of the system's own buttons. In the manner
    /// of Windows it is quieter while another window has the keyboard.
    pub fn title_ink(&self) -> Color {
        let c = &self.look.colors;
        if self.ground.front || !self.look.is_windows() {
            c.ink
        } else {
            c.quiet
        }
    }

    /// Has the window the corners that belong to the style it is in. There is no window in a picture
    /// or a test.
    fn round_window(&mut self) {
        let round = self.look.is_mac();
        let is_known = round == self.ground.round || self.requests.window.get().is_none();
        if !is_known && maia_desktop::window::round(round) {
            self.ground.round = round;
        }
    }

    /// Sees how far the bars of macOS are down over a window that fills the screen. True when that
    /// is another number, which is followed at once: they move by themselves.
    fn poll_cover(&mut self, tx: &mut Tx) -> bool {
        let covered = if self.look.is_mac() {
            maia_desktop::window::covered(&self.engines.bell.wake())
        } else {
            0.0
        };
        #[cfg(test)]
        let covered = covered.max(self.ground.posed_cover);
        // What the system covers is as large at every size of the text.
        let covered = (covered / self.zoom()).ceil();
        let is_new = covered.total_cmp(&self.ground.covered).is_ne();
        if is_new {
            self.ground.covered = covered;
            tx.instant();
        }
        is_new
    }

    /// Asks for what is set, and takes in what the system has made of it.
    pub(crate) fn poll_ground(&mut self, tx: &mut Tx) -> bool {
        self.round_window();
        let wanted = material(self.settings.window_ground);
        if wanted != self.ground.asked {
            self.ground.asked = wanted;
            tx.set_window_backdrop(wanted);
            if !wanted.is_active() {
                tx.set_window_transparent(false);
            }
        }
        // The material is light or dark as the theme is, not as the desktop.
        let scheme = match (wanted.is_active(), self.look.colors.dark) {
            (false, _) => ColorScheme::System,
            (true, true) => ColorScheme::Dark,
            (true, false) => ColorScheme::Light,
        };
        if scheme != self.ground.scheme {
            self.ground.scheme = scheme;
            tx.set_color_scheme(scheme);
        }
        let desktop = self.engines.appearance.as_ref().map(Watch::get);
        let is_let = desktop.is_some_and(|it| it.translucent && !it.high_contrast);
        let through = wanted.is_active() && is_let && self.ground.there.get();
        let is_new = self.poll_cover(tx);
        if through == self.ground.through {
            return is_new;
        }
        self.ground.through = through;
        self.look = Rc::new(self.dressed(self.theme()));
        true
    }
}
