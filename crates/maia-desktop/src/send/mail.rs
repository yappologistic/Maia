//! A new mail with files attached to it.

use std::path::PathBuf;

use crate::mime::Launcher;
use crate::sys;

/// Opens a new mail with `files`, absolute paths, attached. Only where
/// [`can::MAIL_FILES`](maia_base::can::MAIL_FILES) says so.
pub fn write(launcher: &Launcher, files: &[PathBuf]) -> Result<(), String> {
    sys::mail::write(launcher, files)
}
