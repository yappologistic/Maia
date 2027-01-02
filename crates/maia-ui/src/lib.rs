//! The parts every screen of Maia is made of, and how they look.
//!
//! Nothing here knows what Maia does. A part takes a [`Look`], what it says and what happens when
//! it is used, and gives back an element. Sizes, corners, type and motion are decided here once,
//! so that a screen only says what is on it.

pub mod icons;
pub mod segoe;
pub mod sf;

mod button;
mod card;
mod choice;
mod dialog;
mod dots;
mod field;
mod files;
mod finder;
mod look;
mod mac;
mod menu;
mod motion;
mod rail;
mod shape;
mod show;
mod slider;
pub mod style;
mod sys;

pub use button::{Button, IconButton, Kind};
pub use card::OnCard;
pub use choice::{LISTS, Segments, Select, check, check_in_line, switch};
pub use dialog::{Dialog, Stamp, as_window, closing_light, scrim};
pub use dots::Dots;
pub use field::{TextField, secret_field, text_area, to_be_replaced};
pub use files::{FileSign, Paper, drive_sign, file_sign, folder_sign};
pub use finder::{Finder, hint};
pub use look::{Inks, Look};
pub use mac::Pane;
pub use maia_glass as glass;
pub use menu::{Entry, Item, Menu, Sign};
pub use motion::{Went, Whence};
pub use rail::{Part, RAIL, in_rail, rail};
pub use shape::Style;
pub use show::{
    badge, chevron, chord, dot, empty, found, hairline, key_caps, late, line, live_text, meter,
    mono, notice, progress, spinner, words,
};
pub use slider::Slider;
