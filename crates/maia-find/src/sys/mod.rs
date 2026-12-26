//! What differs between the systems.
//!
//! - `caches`: what tools downloaded and fetch again
//! - `ports`: what listens on the network
//! - `programs`: what runs, and what it has open
//! - `snapshots`: earlier copies that the system keeps of files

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

pub(crate) use system::caches;
pub(crate) use system::ports;
pub(crate) use system::programs;
pub(crate) use system::snapshots;
