//! The colours of pictures, and sorting a folder of them by colour.

mod order;
mod palette;
#[cfg(test)]
mod tests;

pub use order::ColourOrder;
pub use palette::{Colours, Rgb, Share, glow, glow_strength, hex, hue, palette, sort_number, tone};
