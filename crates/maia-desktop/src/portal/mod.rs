//! What an application asks for when it opens Maia as its dialog for files, and how that goes
//! between the desktop's part of Maia and the window.
//!
//! One window, `maia --pick`, serves one request: it reads it from its input and writes the
//! answer to its output. A picker that crashes or is closed by the application takes nothing
//! else with it.

mod pipe;
mod request;

pub use request::{Answer, Choice, Ending, Filter, Mode, Pick, Rule};
