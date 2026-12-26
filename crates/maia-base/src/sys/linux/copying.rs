//! What copying takes from the kernel besides reading and writing.

use std::fs::File;
use std::io;
use std::path::Path;

use rustix::fs::{Advice, fadvise};

use crate::files::open_plain;

pub(crate) fn from_the_disk(path: &Path) -> io::Result<File> {
    let file = open_plain(path).ok_or(io::ErrorKind::NotFound)?;
    fadvise(&file, 0, None, Advice::DontNeed)?;
    Ok(file)
}
