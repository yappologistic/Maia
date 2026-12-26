//! Extended attributes: words that a file carries besides its content.

use std::io;
use std::path::Path;

use rustix::fs::{XattrFlags, getxattr, removexattr, setxattr};
use rustix::io::Errno;

/// The attribute `name`, when the file has one that is short enough to be meant for people. A
/// link's target is asked.
pub(super) fn read(path: &Path, name: &str) -> Option<Vec<u8>> {
    let mut value = [0_u8; 4096];
    let length = getxattr(path, name, &mut value[..]).ok()?;
    value.get(..length).map(<[u8]>::to_vec)
}

/// Gives the file the attribute `name`, or takes it away.
pub(super) fn write(path: &Path, name: &str, value: Option<&[u8]>) -> io::Result<()> {
    let done = match value {
        Some(value) => setxattr(path, name, value, XattrFlags::empty()),
        None => match removexattr(path, name) {
            Err(super::notes::NONE) => Ok(()),
            done => done,
        },
    };
    done.map_err(|error| match error {
        Errno::NOTSUP => io::Error::other("This drive can't keep tags"),
        error => error.into(),
    })
}
