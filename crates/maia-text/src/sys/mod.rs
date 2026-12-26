//! What differs between the systems.
//!
//! - `replace`: a file put in the place of another, with all that is not its content taken over
//! - `watch`: waiting for a file to change

#[cfg(unix)]
#[path = "unix/replace.rs"]
pub(crate) mod replace;
#[cfg(windows)]
#[path = "windows/replace.rs"]
pub(crate) mod replace;

#[cfg(target_os = "linux")]
#[path = "linux/watch.rs"]
pub(crate) mod watch;
#[cfg(not(target_os = "linux"))]
#[path = "looking.rs"]
pub(crate) mod watch;

/// A file with nothing in it, for a program that wants one.
pub(crate) const NOTHING: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// What ended the waiting for a file to change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// Something was done to the file.
    Changed,
    /// There is another file by this name.
    Replaced,
    /// Nobody wants to know any more.
    Stopped,
}
