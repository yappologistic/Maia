//! The keys that commands come with where a system has customs of its own.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "macos", windows)))]
mod others;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos as system;
#[cfg(not(any(target_os = "macos", windows)))]
use others as system;
#[cfg(windows)]
use windows as system;

/// Whether commands are given with another key than Control.
pub const CONTROL_APART: bool = system::CONTROL_APART;
pub(crate) use system::KEYS;
