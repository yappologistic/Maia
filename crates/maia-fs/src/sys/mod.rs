//! What differs between the systems.
//!
//! - `about`: what a file says about itself, for a list
//! - `notes`: what is written on a file besides its content: its tags, and where it came from

#[cfg(unix)]
#[path = "unix/attribute.rs"]
mod attribute;
#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod system;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod system;

pub(crate) use system::{about, notes};
