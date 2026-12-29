//! What every other crate of Maia stands on: where files belong, how programs are run,
//! how work leaves the frame, and how sizes, times and names are written for a person.
//!
//! Nothing here knows the interface. Background work holds a [`Wake`] and calls it when it
//! has something new; who is woken is not its business.
//!
//! What differs between Linux, macOS and Windows is in `sys`, the only place in the workspace
//! where `unsafe` is allowed. Each use says why it is sound.

pub mod crash;
pub mod dots;
pub mod files;
pub mod folder;
pub mod internet;
pub mod meant;
pub mod mounts;
pub mod names;
pub mod output;
pub mod paths;
pub mod people;
pub mod say;
mod sys;
pub mod text;
pub mod time;
pub mod tool;
pub mod uri;
mod wake;
pub mod watch;
pub mod words;
pub mod work;

pub use sys::{
    InFront, Sockets, can, extents, memory, network, own, pipes, random, signals, terminal,
};
pub use wake::Wake;
