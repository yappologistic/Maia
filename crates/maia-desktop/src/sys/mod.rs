//! What differs between the desktops that Maia runs on.
//!
//! Every system has a module with the same names and the same functions in it, so nothing
//! outside asks which system it is on.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(unix)]
mod unix;

#[cfg(target_os = "linux")]
pub(crate) use linux::*;
