//! What copying takes from the system besides reading and writing.

use std::fs::File;
use std::io;
use std::path::Path;

use rustix::fs::fcntl_nocache;

use crate::files::open_plain;

pub(crate) fn from_the_disk(path: &Path) -> io::Result<File> {
    let file = open_plain(path).ok_or(io::ErrorKind::NotFound)?;
    fcntl_nocache(&file, true)?;
    Ok(file)
}
