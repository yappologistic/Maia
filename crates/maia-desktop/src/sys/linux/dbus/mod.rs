//! The part of D-Bus that Maia speaks: the desktop's portal, "Show in folder", starting
//! applications, and the drive service.
//!
//! A message is read by [`message`] and [`value`], which take nothing on trust; [`Bus`] is the
//! one connection type for asking, answering and listening. Everything here blocks for a
//! bounded time, so it belongs on a worker: a missing or dead bus never holds up the window.

mod bus;
mod message;
mod object;
pub(crate) mod service;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
mod value;

pub(crate) use bus::{Bus, Failure, Ownership, Voice, session_address, system_address};
pub(crate) use message::{Kind, Message};
pub(crate) use object::{Answer, Object};
pub(crate) use value::Value;

/// The bus itself, as a name, a path and an interface.
pub(crate) const DAEMON: (&str, &str, &str) = (
    "org.freedesktop.DBus",
    "/org/freedesktop/DBus",
    "org.freedesktop.DBus",
);
