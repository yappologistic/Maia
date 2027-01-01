//! Where glass is drawn at all.

/// Whether this program has the painters in it: on macOS, whose style it is, in its own tests, and with the
/// feature `everywhere`, which is for tests and for pictures of others. Where this is false, glass is a plain colour
/// and nothing of the rest is in the program.
pub(crate) const DRAWN: bool = cfg!(any(target_os = "macos", feature = "everywhere", test));

/// Whether the processor's painter stands back, so that a picture shows what the graphics card
/// draws. Only programs for tests and pictures look at `GLASS_CARD`.
pub(crate) fn only_card() -> bool {
    cfg!(feature = "everywhere") && std::env::var_os("GLASS_CARD").is_some()
}

/// Whether the machines that test this must have a graphics card that can be used.
#[cfg(test)]
pub(crate) fn has_card() -> bool {
    cfg!(target_os = "macos")
}
