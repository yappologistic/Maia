//! Linux: the desktop is spoken to over D-Bus, and what is installed is told by the files that
//! the specifications of freedesktop.org name.

mod admin;
pub(crate) mod appearance;
mod dbus;
pub(crate) mod devices;
pub(crate) mod drives;
pub(crate) mod firewall;
mod install;
pub(crate) mod join;
mod keyfile;
mod manager;
pub(crate) mod network;
pub(crate) mod portal;
pub(crate) mod program;
pub(crate) mod programs;
pub(crate) mod session;
pub(crate) mod update;
pub(crate) mod wallpaper;

#[cfg(test)]
pub(crate) use super::unix::testing;
pub(crate) use super::unix::{door, socket};
