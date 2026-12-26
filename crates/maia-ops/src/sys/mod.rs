//! What differs between the systems.
//!
//! - `copying`: one file into another, with all that is known of it
//! - `trash`: where a system keeps what was thrown away, and how it gets there

#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod system;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod system;
#[cfg(unix)]
mod unix;

pub(crate) use system::{copying, trash};
