//! How the keys of this system are written.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod others;

#[cfg(target_os = "macos")]
pub(crate) use macos::{CAPS, TOGETHER};
#[cfg(not(target_os = "macos"))]
pub(crate) use others::{CAPS, TOGETHER};
