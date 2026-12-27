//! The engine of the terminal pane: shells on terminals of their own, what they print as rows of
//! text with colours, and what the person types as programs expect it.
//!
//! - [`Shells`] are the tabs of the pane. Each is a [`Shell`]: input goes in, a [`View`] of its
//!   lines comes out, and it knows what is selected, searched for and linked.
//! - [`Pty`] runs one program, [`Emulator`] turns its output into a [`Screen`].
//! - A [`Line`] that did not change is handed out again as the same `Arc`, so whoever draws can
//!   keep what was shaped for it.
//!
//! What programs print is not trusted. Nothing they write is sent back to the shell, what is
//! kept of it is bounded, and they cannot set the clipboard.

mod cell;
mod emulator;
mod goal;
mod history;
mod keys;
mod line;
mod link;
mod mouse;
mod palette;
mod program;
mod prompt;
mod pty;
mod row;
mod screen;
mod search;
mod shell;
mod shells;
mod sys;
#[cfg(test)]
mod tests;

pub use cell::{Cell, Colour, Looks, Style};
pub use emulator::Emulator;
pub use goal::Goal;
pub use history::HISTORY_BYTES;
pub use keys::{Key, key_bytes, paste_bytes, text_bytes};
pub use line::{Hyperlink, Line, Pinned, Span as StyledSpan};
pub use link::{Target, link_at, resolve, split_line};
pub use mouse::{Button, Encoding, Modifiers, Mouse, MouseEvent, Tracking};
pub use palette::{Paint, Palette, Rgb};
pub use program::Program;
pub use pty::Pty;
pub use screen::read::{Cursor, Place, Span, View};
pub use screen::{CursorShape, Screen, Size};
pub use search::{MOST_MATCHES, Search};
pub use shell::{Name, Shell};
pub use shells::{Panel, Shells};
