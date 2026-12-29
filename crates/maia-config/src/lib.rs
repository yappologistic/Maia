//! What the person chose and what Maia remembers for them: settings, places, saved views, the
//! windows as they were left, the commands and their keys.
//!
//! The files are the ones Maia has always written, and every change to them has to read what is
//! there. See `docs/files.md`.

mod before;
pub mod commands;
mod foreign;
pub mod keys;
mod read;
pub mod saved;
pub mod session;
pub mod settings;
pub mod shared;
mod sys;
pub mod visits;

pub use before::Before;
pub use commands::{Category, Command};
pub use keys::Keymap;
pub use saved::Saved;
pub use session::Session;
pub use settings::Settings;
pub use shared::Known;
