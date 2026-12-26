//! What every other crate of Maia stands on: where files belong, how programs are run,
//! how work leaves the frame, and how sizes, times and names are written for a person.
//!
//! Nothing here knows the interface. Background work holds a [`Wake`] and calls it when it
//! has something new; who is woken is not its business.
//!
//! The system calls that `rustix` does not wrap are in `sys`, the only place in the
//! workspace where `unsafe` is allowed. Each use says why it is sound.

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

pub use sys::confine::Sockets;
pub use sys::{extents, memory, network, signals};
pub use wake::Wake;
