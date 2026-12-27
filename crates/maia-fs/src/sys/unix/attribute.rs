//! Extended attributes: words that a file carries besides its content.

use std::io;
use std::path::Path;

use rustix::fs::{XattrFlags, getxattr, removexattr, setxattr};
use rustix::io::Errno;

/// The most that Linux keeps in one, and more than what is meant for people has.
const LONGEST: usize = 64 << 10;

/// The attribute `name`. Nothing when the file has no such, or its disk has none at all; an
/// error when it is there and cannot be read. A link's target is asked.
pub(super) fn read(path: &Path, name: &str) -> io::Result<Vec<u8>> {
    let mut short = [0_u8; 1024];
    match getxattr(path, name, &mut short[..]) {
        Ok(length) => Ok(short.get(..length).unwrap_or_default().to_vec()),
        Err(super::notes::NONE | Errno::NOTSUP) => Ok(Vec::new()),
        Err(Errno::RANGE) => {
            let mut value = vec![0; LONGEST];
            let length = getxattr(path, name, &mut value[..])?;
            value.truncate(length);
            Ok(value)
        }
        Err(error) => Err(error.into()),
    }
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
