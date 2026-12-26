//! System calls without a safe wrapper elsewhere. Everything `unsafe` in Maia is below here.
#![expect(
    unsafe_code,
    reason = "the one place for it; every block says why it is sound"
)]

pub(crate) mod clock;
pub(crate) mod confine;
pub mod extents;
pub mod memory;
pub mod network;
pub(crate) mod process;
pub mod signals;
