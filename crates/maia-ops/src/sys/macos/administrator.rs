//! Nothing here can be done as an administrator, and it is not offered.

use std::io;

use maia_base::tool::Tools;
use maia_base::work::Cancel;

use crate::administrator::Errand;

pub(crate) const COPIED: &str = "";
pub(crate) const MOVED: &str = COPIED;

pub(crate) fn available(_tools: &Tools) -> bool {
    false
}

pub(crate) fn carry_out(_errand: &Errand, _tools: &Tools, _cancel: &Cancel) -> io::Result<()> {
    Err(io::ErrorKind::PermissionDenied.into())
}
