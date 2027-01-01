//! Where glass is drawn at all.

/// Whether this program has the painters in it: only with the feature `everywhere`, which is for
/// tests and for pictures, until the painter for the graphics card is there. Where this is false,
/// glass is a plain colour and nothing of the rest is in the program.
pub(crate) const DRAWN: bool = cfg!(feature = "everywhere");
