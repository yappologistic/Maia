//! Glass in the manner of macOS 26, drawn on Rune: a surface that bends, blurs and tints what is
//! behind it.
//!
//! The crate knows nothing of Maia. Whoever wants glass says what kind and shape it has, and puts
//! it on an element:
//!
//! ```
//! use maia_glass::{Environment, Glass};
//!
//! let around = Environment { dark: true, ..Environment::default() };
//! let glass = Glass::regular().capsule();
//! let ink = glass.ink(around).primary;
//! let button = glass.on(rune::text("Open").color(ink), around);
//! # let _ = button;
//! ```
//!
//! The element keeps its place, its size, its children and what it does when pressed. Only its
//! ground is glass. Everything that depends on the settings of the system is in [`Environment`].

// This crate is built for speed and the rest of Maia for size. What is used on every system is
// marked `#[inline]`: it is then built with the program, and Linux and Windows pay nothing for it.

mod card;
mod cpu;
mod environment;
mod glass;
mod model;
mod outline;
mod paint;
mod scroll_edge;
mod slot;
mod sys;
#[cfg(test)]
mod tests;

pub use environment::Environment;
pub use glass::{Beneath, Glass, Ink, Shape, State};
pub use paint::Painting;

/// Whether glass is drawn in this program. Where it is not, [`Painting`] has nothing to do and need
/// not be given to a window.
pub const DRAWN: bool = sys::DRAWN;
pub use scroll_edge::{ScrollEdge, Side};
