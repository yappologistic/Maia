//! The manners of Windows 11 and of macOS: where each can be had, and what belongs to it.
//!
//! Each is one switch in Options, on the system it comes from and nowhere else.
//!
//! That of macOS has settings of its own for what it wears, the ones called `mac_`, and leaves
//! those for every other look alone. So nothing has to be remembered while it is on, and a file of
//! settings that goes from one computer to another says the same on both.
//!
//! That of Windows came first and takes the settings that all looks share. Turning it on chooses a
//! theme, a ground for the window, the icons, the fonts and the signs of the system, and remembers
//! what was there, which comes back when it is turned off; see [`Settings::set_windows_style`].
//!
//! Settings that come from a system with a style to one without are read as if it were off, and go on
//! saying what they said. The shapes are drawn by the shared parts, which ask the look.

use maia_base::time::{self, Patterns, Room, Way};
use maia_base::{can, say};
use maia_config::{Keymap, Settings};
use maia_desktop::appearance::Appearance;
use maia_fs::look::Folders;
use maia_theme::{Colors, OF_MAC, OF_WINDOWS, Theme};
use maia_ui::Style;

use crate::app::App;

/// Maia's own themes of the strongest contrast, the light one and the dark one.
const STRONGEST: (&str, &str) = ("HighContrastLight", "HighContrastDark");

/// What of the desktop's own choices the look follows besides light and dark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Told {
    /// The accent colour, each part from 0 to 1.
    accent: Option<[f32; 3]>,
    /// The same as Windows has it in light windows and in dark ones.
    shades: Option<[[f32; 3]; 2]>,
    /// Whether the strongest contrast is wanted, which has a way of its own.
    strong: bool,
    /// The colours that Windows has for it.
    contrast: Option<[[f32; 3]; 4]>,
    /// Whether anything may be seen through what lies over something else.
    clear: bool,
}

impl Default for Told {
    fn default() -> Self {
        Self {
            accent: None,
            shades: None,
            strong: false,
            contrast: None,
            clear: true,
        }
    }
}

impl Told {
    pub fn of(now: &Appearance) -> Self {
        Self {
            accent: now.accent,
            shades: now.shades,
            strong: now.high_contrast,
            contrast: now.contrast,
            clear: now.translucent,
        }
    }

    /// How strong the glass is with `settings`: only the style of macOS has any, where macOS is not
    /// asked to see nothing through things.
    pub fn glass(self, settings: &Settings) -> f32 {
        if worn(settings) == Style::Mac && self.clear {
            1.0
        } else {
            0.0
        }
    }

    /// `theme` in the accent of the desktop, when it is one that takes it. Who has the strongest
    /// contrast of the desktop on gets that of macOS with macOS's own contrast, and in place of that
    /// of Windows Maia's own theme for it, in the colours of the contrast theme that Windows has on.
    pub fn dress(self, theme: &Theme) -> Theme {
        if self.strong && theme.is_of(OF_WINDOWS) {
            let [light, dark] = [STRONGEST.0, STRONGEST.1].map(maia_theme::by_id);
            if let Some(colors) = self.contrast {
                return light.in_contrast(dark, colors);
            }
            return if theme.is_dark() { dark } else { light }.clone();
        }
        let theme = theme.with_accent(self.accent).with_shades(self.shades);
        if self.strong && theme.is_of(OF_MAC) {
            theme.stronger()
        } else {
            theme
        }
    }

    /// The style that the parts have with `settings` in these `colors`. That of Windows gives way
    /// to the strongest contrast, which has a way of its own there; that of macOS has one itself.
    pub fn style(self, settings: &Settings, colors: &Colors) -> Style {
        match worn(settings) {
            Style::Windows if colors.strong || self.strong => Style::Own,
            style => style,
        }
    }
}

/// The style that this system has besides Maia's own.
fn had() -> Option<Style> {
    if let Some(style) = played() {
        Some(style)
    } else if can::WINDOWS_STYLE {
        Some(Style::Windows)
    } else if can::MAC_STYLE {
        Some(Style::Mac)
    } else {
        None
    }
}

/// Whether this system has such a look, for Maia to take on.
pub fn is_had(style: Style) -> bool {
    had() == Some(style)
}

/// The style that `settings` ask for, where it can be had.
pub fn worn(settings: &Settings) -> Style {
    match had() {
        Some(Style::Windows) if settings.windows_style => Style::Windows,
        Some(Style::Mac) if settings.mac_style => Style::Mac,
        _ => Style::Own,
    }
}

/// Which keys do what: those the person chose, and in the style of macOS Return as in Finder.
pub fn keymap(settings: &Settings) -> Keymap {
    if worn(settings) == Style::Mac {
        Keymap::as_in_finder(&settings.hotkeys)
    } else {
        Keymap::new(&settings.hotkeys)
    }
}

/// Whether `theme` can be chosen here: one that belongs to a style can where that is.
pub fn is_offered(theme: &Theme) -> bool {
    (is_had(Style::Windows) || !theme.is_of(OF_WINDOWS))
        && (is_had(Style::Mac) || !theme.is_of(OF_MAC))
}

/// The name of the theme that `settings` say for the style that is worn.
pub fn chosen(settings: &Settings) -> &str {
    if worn(settings) != Style::Mac {
        &settings.theme
    } else if settings.mac_theme.is_empty() {
        OF_MAC.0
    } else {
        &settings.mac_theme
    }
}

/// Whether the window is light or dark as the desktop is, in the style that is worn.
pub fn follows_desktop(settings: &Settings) -> bool {
    match worn(settings) {
        Style::Mac => settings.mac_follow_system_theme,
        _ => settings.follow_system_theme,
    }
}

/// Sets [`follows_desktop`] for the style that is worn.
pub fn follow_desktop(settings: &mut Settings, on: bool) {
    match worn(settings) {
        Style::Mac => settings.mac_follow_system_theme = on,
        _ => settings.follow_system_theme = on,
    }
}

/// Whether what opens, closes and changes place glides, in the style that is worn. In those of
/// Windows and macOS it does until somebody turns it off, as in every program there.
pub fn glides(settings: &Settings) -> bool {
    match worn(settings) {
        Style::Own => settings.smooth_animations,
        Style::Windows | Style::Mac => settings.style_animations,
    }
}

/// Sets [`glides`] for the style that is worn.
pub fn set_glides(settings: &mut Settings, on: bool) {
    match worn(settings) {
        Style::Own => settings.smooth_animations = on,
        Style::Windows | Style::Mac => settings.style_animations = on,
    }
}

/// Whether every other row has a ground of its own, in the style that is worn.
pub fn has_stripes(settings: &Settings) -> bool {
    match worn(settings) {
        Style::Mac => settings.mac_alt_rows,
        _ => settings.alt_rows,
    }
}

/// Sets [`has_stripes`] for the style that is worn.
pub fn set_stripes(settings: &mut Settings, on: bool) {
    match worn(settings) {
        Style::Mac => settings.mac_alt_rows = on,
        _ => settings.alt_rows = on,
    }
}

/// Whether items have boxes to choose them by, in the style that is worn.
pub fn has_boxes(settings: &Settings) -> bool {
    match worn(settings) {
        Style::Mac => settings.mac_selection_boxes,
        _ => settings.selection_boxes,
    }
}

/// Sets [`has_boxes`] for the style that is worn.
pub fn set_boxes(settings: &mut Settings, on: bool) {
    match worn(settings) {
        Style::Mac => settings.mac_selection_boxes = on,
        _ => settings.selection_boxes = on,
    }
}

/// Whether folders stand before files, in the style that is worn.
pub fn has_folders_first(settings: &Settings) -> bool {
    match worn(settings) {
        Style::Mac => settings.mac_folders_first,
        _ => settings.folders_first,
    }
}

/// Where folders stand, in the style that is worn: among the files as in Finder, or after them.
pub fn folders(settings: &Settings) -> Folders {
    match worn(settings) {
        _ if has_folders_first(settings) => Folders::First,
        Style::Mac => Folders::Among,
        _ => Folders::Last,
    }
}

/// Sets [`has_folders_first`] for the style that is worn.
pub fn set_folders_first(settings: &mut Settings, on: bool) {
    match worn(settings) {
        Style::Mac => settings.mac_folders_first = on,
        _ => settings.folders_first = on,
    }
}

/// Whether what is in folders is added up, in the style that is worn.
pub fn adds_up(settings: &Settings) -> bool {
    match worn(settings) {
        Style::Mac => settings.mac_folder_sizes,
        _ => settings.folder_sizes,
    }
}

/// Sets [`adds_up`] for the style that is worn.
pub fn set_adds_up(settings: &mut Settings, on: bool) {
    match worn(settings) {
        Style::Mac => settings.mac_folder_sizes = on,
        _ => settings.folder_sizes = on,
    }
}

/// Has `settings` say `theme`, for the style that is worn and no other.
pub fn choose(settings: &mut Settings, theme: &Theme) {
    let own = if worn(settings) == Style::Mac {
        &mut settings.mac_theme
    } else {
        &mut settings.theme
    };
    theme.id.clone_into(own);
}

/// Whether the theme of the style that is worn is the one that Maia came with.
pub fn is_usual(settings: &Settings) -> bool {
    let mut usual = settings.clone();
    back_to_the_usual(&mut usual);
    maia_theme::by_id(chosen(settings)).id == maia_theme::by_id(chosen(&usual)).id
}

/// Has `settings` say the theme that Maia came with, for the style that is worn.
pub fn back_to_the_usual(settings: &mut Settings) {
    let usual = Settings::default();
    if worn(settings) == Style::Mac {
        settings.mac_theme = usual.mac_theme;
    } else {
        settings.theme = usual.theme;
    }
}

/// `theme`, or a plain one in the same shade where it belongs to a style that is not here.
pub fn theme(theme: &'static Theme) -> &'static Theme {
    if is_offered(theme) {
        theme
    } else {
        maia_theme::following("", theme.is_dark())
    }
}

/// Turns that of Windows on or off in `settings`: the switch in Options.
pub fn turn(settings: &mut Settings, on: bool) {
    let theme = given(settings);
    settings.set_windows_style(on, theme);
}

/// The theme that goes with it in place of the one in `settings`, as light or dark as that.
fn given(settings: &Settings) -> &'static str {
    let (light, dark) = OF_WINDOWS;
    if maia_theme::by_id(&settings.theme).is_dark() {
        dark
    } else {
        light
    }
}

/// What a file of `settings` says on this system: it may come from one that has the style.
pub fn read(settings: &Settings) -> Settings {
    if is_had(Style::Windows) {
        settings.clone()
    } else {
        settings.without_windows(given(settings))
    }
}

/// What is written for `settings`, which [`read`] made of `file` and a person has changed since.
pub fn written(settings: &Settings, file: &Settings) -> Settings {
    if is_had(Style::Windows) {
        settings.clone()
    } else {
        settings.with_windows_of(file, given(file))
    }
}

/// The style of the system that a test or a picture plays. No release does.
#[cfg(not(any(test, feature = "pictures")))]
const fn played() -> Option<Style> {
    None
}

impl App {
    /// The moment `seconds` after 1970 as the person writes dates, in `room`. Without a pattern of
    /// their own the style of macOS has the words of its file manager, in the order and with the
    /// clock that are set there. Until those are read it is the American way.
    pub fn dated(&self, seconds: i64, room: Room) -> String {
        let own = &self.settings.date_format;
        if own.is_empty() && self.look.is_mac() {
            as_told(time::way().as_deref(), seconds, time::now(), room)
        } else {
            time::date(seconds, own)
        }
    }

    /// A size in a list. The style of macOS has as many digits of it as its file manager.
    pub fn sized(&self, bytes: u64) -> String {
        match time::way().filter(|_| self.look.is_mac()) {
            Some(way) => way.size(bytes),
            None => say::size(bytes),
        }
    }
}

/// The moment `seconds` after 1970 seen from `now`, written the way that macOS says.
fn as_told(way: Option<&Way>, seconds: i64, now: i64, room: Room) -> String {
    let form = match room {
        Room::Wide => 0,
        Room::Narrow => 1,
        Room::Day => 2,
    };
    match way {
        Some(way) => way.say(form, seconds, now),
        None => time::as_macos(seconds, now, Patterns::AMERICAN, room),
    }
}

#[cfg(any(test, feature = "pictures"))]
pub use play::play;
#[cfg(any(test, feature = "pictures"))]
use play::played;

#[cfg(any(test, feature = "pictures"))]
mod play {
    use std::cell::Cell;

    use maia_ui::Style;

    thread_local! {
        static PLAYED: Cell<Option<Style>> = const { Cell::new(None) };
    }

    pub(super) fn played() -> Option<Style> {
        PLAYED.get()
    }

    /// Has the thread that draws take this system for one that has `style`, or again for what
    /// it is.
    pub fn play(style: Option<Style>) {
        PLAYED.set(style);
    }
}

#[cfg(test)]
mod tests {
    use maia_base::time::{Form, Names, Near};

    use super::*;

    #[test]
    fn a_date_has_the_order_and_the_clock_that_macos_says() {
        let near = |before: &str| Near {
            ago: 0,
            before: before.to_owned(),
            after: String::new(),
        };
        let form = |whole, clock, before| Form::new(whole, clock, vec![near(before)]).unwrap();
        let way = Way {
            forms: vec![
                form("d. M. y 'um' HH:mm", "HH:mm", "Today at "),
                form("dd.MM.yy, HH:mm", "HH:mm", "Today, "),
                form("dd.MM.yy", "", "Today"),
            ],
            names: Names::default(),
            point: ",".to_owned(),
        };
        let at = |day, hour| time::from_local(2026, 12, day, hour, 5, 0).unwrap();
        let said = |way, day| {
            [Room::Wide, Room::Narrow, Room::Day]
                .map(|room| as_told(way, at(day, 21), at(24, 23), room))
        };
        assert_eq!(
            said(Some(&way), 24),
            ["Today at 21:05", "Today, 21:05", "Today"]
        );
        let before = ["3. 12. 2026 um 21:05", "03.12.26, 21:05", "03.12.26"];
        assert_eq!(said(Some(&way), 3), before);
        assert_eq!(said(None, 3)[2], "12/3/26");
    }
}
