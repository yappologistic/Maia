//! The shells of each system. All of them offer the same function.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
pub(crate) mod windows;

#[cfg(target_os = "linux")]
pub(crate) use linux::shell;
#[cfg(target_os = "macos")]
pub(crate) use macos::shell;
#[cfg(windows)]
pub(crate) use windows::shell;
