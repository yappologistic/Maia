//! What differs between the systems.
//!
//! - `administrator`: doing something with an administrator's rights
//! - `archives`: how the programs for archives speak
//! - `checksum`: the digits that tell whether two files are the same
//! - `copying`: one file into another, with all that is known of it
//! - `disks`: which disk is under a path
//! - `permissions`: changing what may be done with files and whose they are
//! - `trash`: where a system keeps what was thrown away, and how it gets there

#[cfg(not(target_os = "linux"))]
mod others;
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

pub(crate) use system::{administrator, archives, checksum, copying, disks, permissions, trash};
