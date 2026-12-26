use std::path::PathBuf;

use crate::mime::Launcher;

/// Never asked for: the address that opens a new mail cannot name files.
pub(crate) fn write(_: &Launcher, _: &[PathBuf]) -> Result<(), String> {
    Err("Files cannot be attached from here".into())
}
