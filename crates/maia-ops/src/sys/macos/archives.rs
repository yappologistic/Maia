//! How the programs for archives speak.

pub(crate) use crate::sys::unix::archives::{
    IS_OWN, LONGEST_COMMAND, NEEDS_SEVEN, SEVEN, UNPACKER, printed, stored,
};

/// English, and names as they are: older ones know no `C.UTF-8`.
pub(crate) const LANGUAGE: &str = "en_US.UTF-8";
