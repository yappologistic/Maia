use std::ffi::OsString;
use std::fs::{self, File, Metadata};
use std::io;
use std::path::Path;

/// No file is marked as a program: its name says that, as it says every other type.
pub(crate) fn is_executable(_: &Metadata) -> bool {
    false
}

/// Who may do what is no matter of a few bits. Others get what a new file has.
pub(crate) fn mode_of(about: &Metadata) -> u32 {
    if about.is_dir() { 0o755 } else { 0o644 }
}

/// Makes a folder. What is in the temporary folder is this person's alone.
pub(crate) fn make_private(folder: &Path) -> io::Result<()> {
    fs::create_dir(folder)
}

/// Whether `file` has the mark of what came from the internet, by which Windows asks before it
/// runs. The mark is a stream beside the content, and a file system without them has none.
pub(crate) fn is_from_the_internet(file: &Path) -> bool {
    let mut mark = OsString::from(file);
    mark.push(":Zone.Identifier");
    File::open(mark).is_ok()
}
