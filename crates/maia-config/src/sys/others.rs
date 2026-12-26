//! Linux and Windows: the keys in the list of the commands are theirs.

use crate::Command;

pub(super) const CONTROL_APART: bool = false;

/// Commands with other keys than in the list.
pub(crate) const KEYS: &[(Command, &[&str])] = &[];
