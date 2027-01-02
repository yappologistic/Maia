//! What differs between the desktops that Maia runs on.
//!
//! Every system has the same modules with the same functions in them, so nothing outside asks
//! which system it is on. `linux` speaks to a desktop of freedesktop.org. `native` is for those
//! where the system itself is the desktop, and leaves to `windows` and `macos` what even those do
//! in two ways. `unix` has what Linux and macOS share.

mod downloads;
// What is only text and order is tested on every system.
#[cfg(any(target_os = "macos", test))]
#[path = "macos/finder.rs"]
mod finder;
// The steps of an update too, which can be made to fail anywhere.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "linux"))]
mod native;
#[cfg(any(windows, test))]
#[path = "windows/openers.rs"]
mod openers;
#[cfg(all(unix, any(target_os = "macos", test)))]
#[path = "macos/update/swap/mod.rs"]
mod swap;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub(crate) use linux::*;
#[cfg(not(target_os = "linux"))]
pub(crate) use native::*;

#[cfg(target_os = "macos")]
pub(crate) use maia_base::own::desktop::{kinds, window};
/// Only macOS is asked what it calls the kinds of files.
#[cfg(not(target_os = "macos"))]
pub(crate) mod kinds {
    /// Nothing to say.
    pub(crate) const fn of_ending(_: &str) -> Option<String> {
        None
    }

    /// Nothing to say.
    pub(crate) const fn of_any() -> Option<String> {
        None
    }
}
/// No other system rounds a window by what is in it.
#[cfg(not(target_os = "macos"))]
pub(crate) mod window {
    /// Nothing to do.
    pub(crate) const fn round(_: bool) -> bool {
        true
    }

    /// Nothing comes over a window that fills the screen.
    pub(crate) const fn covered(_: &maia_base::Wake) -> f32 {
        0.0
    }
}
