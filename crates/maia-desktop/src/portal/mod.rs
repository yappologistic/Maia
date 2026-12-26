//! Maia as the desktop's Open and Save dialog: a backend for xdg-desktop-portal's
//! `FileChooser`.
//!
//! Applications ask the portal for a file; the portal hands the request to the backend that
//! its `portals.conf` names. `maia --portal` is that backend: the bus starts it when the
//! portal first needs it, and it answers each call by starting `maia --pick`, a window of its
//! own that reads the request from its input and writes the answer to its output. One window
//! for each request keeps the backend small and lets a picker that crashes or is closed by the
//! application take nothing else with it.

mod backend;
mod pipe;
mod request;
mod routing;
#[cfg(test)]
mod tests;

pub use backend::{Stop, program, run_backend, serve, window};
pub use request::{Answer, Choice, Ending, Filter, Mode, Pick, Rule};
pub use routing::{Routing, Version};

/// The name of the backend on the bus.
pub const NAME: &str = "org.freedesktop.impl.portal.desktop.maia";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.impl.portal.FileChooser";
