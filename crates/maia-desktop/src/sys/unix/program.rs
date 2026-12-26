use std::fs::{DirBuilder, Metadata};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use maia_base::tool::Tools;

/// Whether anybody may run the file.
pub(crate) fn is_executable(about: &Metadata) -> bool {
    mode_of(about) & 0o111 != 0
}

/// Who may do what with a file.
pub(crate) fn mode_of(about: &Metadata) -> u32 {
    about.permissions().mode() & 0o7777
}

/// Makes a folder for this person alone.
pub(crate) fn make_private(folder: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(folder)
}

/// The program that writes zips.
pub(crate) fn packer(tools: &Tools) -> io::Result<PathBuf> {
    const NAME: &str = "bsdtar";
    let missing = || io::Error::new(io::ErrorKind::NotFound, format!("{NAME} is not installed"));
    tools.find(NAME).ok_or_else(missing)
}
