//! Systems that are their own desktop: Windows and macOS. They are asked by what
//! [`maia_base::own::desktop`] and their own programs offer.

pub(crate) mod appearance;
pub(crate) mod devices;
pub(crate) mod drives;
pub(crate) mod firewall;
pub(crate) mod join;
pub(crate) mod mail;
pub(crate) mod network;
pub(crate) mod program;
pub(crate) mod programs;
pub(crate) mod session;
pub(crate) mod update;
pub(crate) mod wallpaper;

#[cfg(target_os = "macos")]
use super::macos as system;
#[cfg(windows)]
use super::windows as system;

pub(crate) use system::{action, door, print};
