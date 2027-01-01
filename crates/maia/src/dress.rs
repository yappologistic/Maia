//! How the window looks: the theme that is chosen, the one that is tried, and the size of it all.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::Receiver;

use maia_base::{can, time};
use maia_config::Settings;
use maia_desktop::appearance::{Scheme, Watch};
use maia_theme::{Behind, Theme};
use maia_ui::{Dots, Look, Style, segoe, sf};
use rune::Tx;

use crate::app::App;
use crate::manner::{self, Told};
use crate::size;

/// The fonts for words and for code that come with Maia.
pub const FAMILIES: (&str, &str) = ("Google Sans Flex", "JetBrains Mono");

/// The same of Windows, as far as they are installed. Windows 11 has the first for words, the
/// second is in all.
const OF_WINDOWS: (&str, &str) = (
    "\"Segoe UI Variable Text\", \"Segoe UI Variable\", \"Segoe UI\"",
    "\"Cascadia Mono\"",
);

/// The same of macOS: San Francisco, which Rune finds by this name and sets as macOS does, each
/// size in its own drawing and with its own room between the letters.
const OF_MAC: (&str, &str) = ("\"System Font\"", "\".SF NS Mono\", \"Menlo\"");

/// The fonts of the system that `style` has.
fn of_system(style: Style) -> Option<(&'static str, &'static str)> {
    match style {
        Style::Own => None,
        Style::Windows => Some(OF_WINDOWS),
        Style::Mac => Some(OF_MAC),
    }
}

/// The style whose `of_mac` or `of_windows` is worn, with the one the system has: on Windows these
/// can be had in Maia's own style too, on macOS in its own only.
fn whose(settings: &Settings, of_mac: bool, of_windows: bool) -> Style {
    match manner::worn(settings) {
        Style::Mac if of_mac => Style::Mac,
        Style::Mac => Style::Own,
        _ if can::OWN_LOOK && of_windows => Style::Windows,
        _ => Style::Own,
    }
}

/// The fonts that words are looked for in: the one called `own` or else those of `style`, then
/// Maia's for the signs that one does not have, or when nobody has it.
fn families(own: &str, style: Style) -> String {
    let clean = |letter: &char| !letter.is_control() && !matches!(letter, '"' | '\'' | ',' | '\\');
    let own: String = own.trim().chars().filter(clean).take(NAME).collect();
    if !own.is_empty() {
        format!("\"{own}\", {}", FAMILIES.0)
    } else if let Some((words, _)) = of_system(style) {
        format!("{words}, {}", FAMILIES.0)
    } else {
        FAMILIES.0.to_owned()
    }
}

/// Letters of the name of a font. None has one half as long.
const NAME: usize = 128;

/// The signs on buttons that the system has, and how it writes dates.
#[derive(Debug, Default)]
pub struct Signs {
    /// Of which style those on the screen are.
    shown: Style,
    reading: Option<Receiver<Vec<Option<String>>>>,
    /// Whether dates are written as the system does, and which way that was.
    dates: (bool, u64),
}

/// Whether the system asks for less movement: in its settings for accessibility.
#[derive(Debug, Default)]
pub struct Calm {
    /// As the view was told last.
    asked: Cell<bool>,
    /// As the look has it.
    heeded: bool,
}

impl App {
    /// The theme that is chosen, as it is shown now.
    pub fn theme(&self) -> &'static Theme {
        theme(&self.settings, self.dark)
    }

    /// Shows the window in `theme` until it is asked for another; `None` goes back to the one
    /// that is chosen.
    pub fn try_theme(&mut self, theme: Option<&Theme>) {
        let mut look = self.dressed(theme.unwrap_or_else(|| self.theme()));
        // The shapes stay those of the chosen one. With them everything has another size, and what
        // the pointer is on would leave it, go back, and come under it again without end.
        look.style = self.dressed(self.theme()).style;
        self.look = Rc::new(look);
    }

    /// How the window looks in `theme`, on the ground it has now.
    pub(crate) fn dressed(&self, theme: &Theme) -> Look {
        let behind = self.ground.behind(&self.settings);
        let mut look = dress_in(&self.settings, theme, behind, self.told);
        look.smooth &= !self.calm.heeded;
        look.active = !look.is_mac() || self.ground.is_in_front();
        look
    }

    /// Whether the system `asks` for less movement. The view alone is told, on every system: the
    /// window is dressed for it with the next frame.
    pub fn heed_calm(&self, asks: bool) {
        if self.calm.asked.replace(asks) != asks {
            self.engines.bell.wake().wake();
        }
    }

    /// Whether the system wants less movement.
    pub fn is_calm(&self) -> bool {
        self.calm.heeded
    }

    /// Lets nothing glide any more once the system asks for that, or again.
    pub(crate) fn poll_calm(&mut self) -> bool {
        let asks = self.calm.asked.get();
        if self.calm.heeded == asks {
            return false;
        }
        self.calm.heeded = asks;
        let glides = manner::glides(&self.settings);
        if glides {
            self.look = Rc::new(self.dressed(self.theme()));
        }
        glides
    }

    /// The desktop is dark, or light. True when the window was not.
    pub fn desktop_is(&mut self, dark: bool) -> bool {
        if self.dark == dark {
            return false;
        }
        self.dark = dark;
        self.look = Rc::new(self.dressed(self.theme()));
        true
    }

    /// Follows the system in how it looks, and takes on its fonts, signs and dates or takes them off,
    /// as it is set. True when something is drawn anew.
    pub(crate) fn poll_worn(&mut self, tx: &mut Tx) -> bool {
        let mut is_new = self.poll_appearance();
        is_new |= self.poll_calm();
        is_new |= self.poll_ground(tx);
        is_new |= self.poll_signs();
        self.poll_font(tx);
        is_new | self.poll_dates()
    }

    /// Draws words in the font that is set. Rune copies what has not changed from one frame to the
    /// next, and other signs are no change to it. Other fonts are, and make it draw everything anew:
    /// so the fonts are named in another way for each style that signs are of.
    fn poll_font(&mut self, tx: &mut Tx) {
        let settings = &self.settings;
        let style = whose(settings, settings.mac_fonts, settings.system_fonts);
        let signs = self.signs.shown;
        if (&self.font.0, self.font.1, self.font.2) != (&self.settings.font_family, style, signs) {
            self.font = (self.settings.font_family.clone(), style, signs);
            let code = match of_system(style) {
                Some((_, code)) => format!("{code}, {}", FAMILIES.1),
                None => FAMILIES.1.to_owned(),
            };
            let other = if signs == Style::Own { "" } else { " " };
            tx.set_font_families(families(&self.font.0, style) + other, code);
        }
    }

    /// Shows the signs of the system on buttons, or Maia's, as it is set. The first time they are
    /// read out of its font or drawn by it, and Maia's stay until that is done.
    fn poll_signs(&mut self) -> bool {
        let settings = &self.settings;
        let wanted = whose(settings, settings.mac_signs, settings.system_signs);
        let is_read = match wanted {
            Style::Own => true,
            Style::Windows => segoe::is_read(),
            Style::Mac => sf::is_read(),
        };
        if !is_read {
            let signs = &mut self.signs;
            // A system has one of the two, so what is being read is what is wanted.
            let reading = signs.reading.get_or_insert_with(|| {
                self.engines.long_errand(move || match wanted {
                    Style::Mac => maia_media::font::system_symbols(&sf::names()),
                    _ => maia_media::font::system_signs(&segoe::codes()),
                })
            });
            let Ok(outlines) = reading.try_recv() else {
                return false;
            };
            signs.reading = None;
            match wanted {
                Style::Mac => sf::keep(outlines, maia_media::font::SIGN),
                _ => segoe::keep(outlines, maia_media::font::SIGN),
            }
        }
        if wanted == self.signs.shown {
            return false;
        }
        self.signs.shown = wanted;
        match wanted {
            Style::Mac => sf::show(),
            _ => segoe::show(wanted == Style::Windows),
        }
        true
    }

    /// Has dates written as the system writes them in the style of macOS, and as Maia does in the
    /// others. True when they are another way than they were.
    fn poll_dates(&mut self) -> bool {
        let wanted = manner::worn(&self.settings) == Style::Mac;
        if std::mem::replace(&mut self.signs.dates.0, wanted) != wanted {
            time::follow_way(wanted);
            if wanted {
                let wake = self.engines.bell.wake();
                self.engines.long_errand(move || {
                    if time::read_way() {
                        wake.wake();
                    }
                });
            }
        }
        let turns = time::way_turns();
        std::mem::replace(&mut self.signs.dates.1, turns) != turns
    }

    pub(crate) fn poll_appearance(&mut self) -> bool {
        let Some(now) = self.engines.appearance.as_ref().map(Watch::get) else {
            return false;
        };
        let told = Told::of(&now);
        let is_followed = manner::worn(&self.settings) != Style::Own || self.theme().takes_accent();
        let is_new = std::mem::replace(&mut self.told, told) != told && is_followed;
        if self.desktop_is(now.scheme == Some(Scheme::Dark)) {
            return true;
        }
        if is_new {
            self.look = Rc::new(self.dressed(self.theme()));
        }
        is_new
    }

    /// How much larger than usual the window is drawn.
    pub fn zoom(&self) -> f32 {
        let of_system = if can::OWN_LOOK {
            self.text_scale.get()
        } else {
            1.0
        };
        enlarged(self.settings.font_size, of_system) * self.look.style.scale()
    }

    /// How much larger the person has the text of all programs in the settings of the system. The
    /// view alone is told.
    pub fn heed_text_scale(&self, scale: f32) {
        self.text_scale.set(scale);
    }

    /// The dots of the screen. What the window is enlarged by is in them.
    pub fn dots(&self) -> Dots {
        Dots::new(self.engines.pictures.density())
    }
}

/// How large the window is with a font of `size`, as people set it, and text that is `of_system`
/// as large as usual in all programs.
fn enlarged(size: f32, of_system: f32) -> f32 {
    let of_system = if of_system.is_finite() {
        of_system.max(1.0)
    } else {
        1.0
    };
    (size::share(size) * of_system).clamp(0.6, 2.5)
}

fn theme(settings: &Settings, dark: bool) -> &'static Theme {
    let theme = if manner::follows_desktop(settings) {
        maia_theme::following(manner::chosen(settings), dark)
    } else {
        maia_theme::by_id(manner::chosen(settings))
    };
    manner::theme(theme)
}

/// How the window looks with `settings` on a desktop that is `dark` or not.
pub fn dress(settings: &Settings, dark: bool) -> Look {
    dress_in(settings, theme(settings, dark), None, Told::default())
}

fn dress_in(settings: &Settings, theme: &Theme, behind: Option<(Behind, f32)>, told: Told) -> Look {
    let theme = told.dress(theme);
    let mut colors = behind.map_or_else(|| theme.colors(), |(it, own)| theme.over(it, own));
    if !settings.syntax_theme {
        colors.code = theme.plain_code();
    }
    Look {
        style: told.style(settings, &colors),
        glass: told.glass(settings),
        round: settings.round_corners,
        still: !settings.animations,
        smooth: settings.animations && manner::glides(settings),
        tooltips: settings.tooltips,
        grounded: settings.rect_buttons,
        room: settings.spacing.clamp(0.7, 1.8),
        ..Look::new(colors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Stage;

    #[test]
    fn larger_text_of_the_system_enlarges_the_window_as_far_as_it_can_be_used() {
        for (size, of_system, seen) in [
            (12.0, 1.0, 1.0),
            (12.0, 1.5, 1.5),
            (15.0, 1.2, 1.5),
            (24.0, 2.25, 2.5),
            (12.0, 0.0, 1.0),
            (12.0, f32::NAN, 1.0),
        ] {
            let is = enlarged(size, of_system);
            assert!((is - seen).abs() < 0.001, "{size} and {of_system}: {is}");
        }
    }

    /// `tests/signs.rs` of `maia-ui` shows why they have to.
    #[test]
    fn the_fonts_get_other_names_with_other_signs_and_the_old_ones_with_maias() {
        // None of them has a counterpart, so nobody else in this program sees another sign.
        sf::keep(vec![], maia_media::font::SIGN);
        let mut stage = Stage::new(&["a.txt"]);
        manner::play(Some(Style::Mac));
        let fonts = |stage: &mut Stage, on: bool| {
            stage.app().settings.mac_style = true;
            stage.app().settings.mac_signs = on;
            stage.rest();
            stage.window.font_families().0.to_owned()
        };
        let maias = fonts(&mut stage, false);
        let of_mac = fonts(&mut stage, true);
        assert_ne!(of_mac, maias);
        assert_eq!(of_mac.trim_end(), maias);
        assert_eq!(fonts(&mut stage, false), maias);
        manner::play(None);
    }

    #[test]
    fn a_font_is_one_name_whatever_is_written() {
        assert_eq!(families(" ", Style::Own), "Google Sans Flex");
        for style in [Style::Windows, Style::Mac] {
            assert_eq!(families("Inter", style), "\"Inter\", Google Sans Flex");
        }
        assert_eq!(
            families("a\", serif,\n b", Style::Own),
            "\"a serif b\", Google Sans Flex"
        );
        assert_eq!(
            families("", Style::Mac),
            "\"System Font\", Google Sans Flex"
        );
        let of_system = families("", Style::Windows);
        assert!(of_system.starts_with("\"Segoe UI Variable Text\", "));
        assert!(of_system.ends_with("\"Segoe UI\", Google Sans Flex"));
    }
}
