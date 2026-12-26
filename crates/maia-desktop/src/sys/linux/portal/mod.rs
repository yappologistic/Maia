//! Maia as the desktop's Open and Save dialog: a backend for xdg-desktop-portal's
//! `FileChooser`.
//!
//! Applications ask the portal for a file; the portal hands the request to the backend that
//! its `portals.conf` names. `maia --portal` is that backend: the bus starts it when the
//! portal first needs it, and it answers each call by starting `maia --pick`.

mod backend;
mod routing;
#[cfg(test)]
mod tests;
mod values;

pub(crate) use backend::run_backend;
pub(crate) use routing::Routing;

/// The name of the backend on the bus.
const NAME: &str = "org.freedesktop.impl.portal.desktop.maia";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.impl.portal.FileChooser";
