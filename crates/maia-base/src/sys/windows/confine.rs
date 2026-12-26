use std::io;
use std::path::Path;
use std::process::Command;

use super::super::Sockets;

/// The system has nothing that a program without rights of its own can shut another one in with.
/// [`crate::can::CONFINE`] says so to whoever would open a stranger's file with one.
#[expect(clippy::unnecessary_wraps, reason = "on other systems it can fail")]
pub(crate) fn confine(_: &mut Command, _: &[&Path], _: Sockets) -> io::Result<()> {
    Ok(())
}

/// Whether a program can be kept from changing files.
#[cfg(test)]
pub(crate) fn keeps_files() -> bool {
    false
}
