//! Letters that are written in more than one way.

use std::borrow::Cow;

/// Names are kept as they were given, and everybody here gives them alike.
pub(crate) fn composed(name: &[u8]) -> Cow<'_, [u8]> {
    name.into()
}
