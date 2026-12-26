//! What every other crate of Maia stands on: where files belong, how programs are run,
//! how work leaves the frame, and how sizes, times and names are written for a person.
//!
//! Nothing here knows the interface. Background work holds a [`Wake`] and calls it when it
//! has something new; who is woken is not its business.
//!
//! What differs between Linux, macOS and Windows is in `sys`, the only place in the workspace
//! where `unsafe` is allowed. Each use says why it is sound.

pub mod crash;
pub mod files;
pub mod names;
pub mod output;
pub mod paths;
pub mod say;
mod sys;
pub mod text;
pub mod time;
pub mod tool;
pub mod uri;
mod wake;
pub mod work;

#[cfg(not(target_os = "linux"))]
pub use sys::desktop;
#[cfg(windows)]
pub use sys::door;
#[cfg(unix)]
pub use sys::peer;
pub use sys::{Sockets, can, extents, memory, network, pipes, random, signals};
pub use wake::Wake;
