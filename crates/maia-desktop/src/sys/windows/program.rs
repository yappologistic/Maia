use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};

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

/// Whether the folder at `path` is shown to people as one thing. Windows has no such folders.
pub(crate) fn is_package(_: &Path) -> bool {
    false
}

/// Shows the dialog of Windows for `files`, and is back when it is closed.
pub(crate) fn properties(files: &[PathBuf]) -> io::Result<()> {
    maia_base::own::desktop::properties(files)
}
