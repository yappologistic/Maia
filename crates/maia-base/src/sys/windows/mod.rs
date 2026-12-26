//! Windows, from version 10 on.

pub mod can;
pub(crate) mod clock;
pub(crate) mod confine;
pub(crate) mod disk;
pub mod extents;
pub mod memory;
pub(crate) mod mounts;
pub mod network;
pub(crate) mod output;
pub mod pipes;
pub(crate) mod places;
pub(crate) mod process;
pub mod signals;
pub(crate) mod watch;
mod wide;
