//! Where glass is drawn at all.

/// Whether this program has the painters in it: on macOS, whose style it is, in its own tests, and
/// with the feature `everywhere`, which is for tests and for pictures of others. Where this is
/// false, glass is a plain colour and nothing of the rest is in the program.
pub(crate) const DRAWN: bool = cfg!(any(target_os = "macos", feature = "everywhere", test));

/// Whether the programs for the graphics card are tried here. Only a Mac draws glass with them. On
/// Windows [`DRAWN`] is false in the program, and its card refuses them or ends the tests: nobody
/// ever needed them there.
#[cfg(test)]
pub(crate) const ON_CARD: bool = cfg!(not(target_os = "windows"));

/// Whether the machines that test this must have a graphics card that can be used.
#[cfg(test)]
pub(crate) fn has_card() -> bool {
    cfg!(target_os = "macos")
}
