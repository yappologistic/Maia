use std::fs::{DirBuilder, Metadata};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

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

/// Never asked for: `can::SYSTEM_PROPERTIES`.
pub(crate) fn properties(_: &[PathBuf]) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
