//! Which file on the disk this Maia is.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::sys;

/// Maia's icon, a PNG of 256 by 256 pixels.
pub const ICON: &[u8] = include_bytes!("../../../assets/maia.png");

/// The program that runs, and how to start it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// The program itself. In an AppImage it is on a mount that goes away with it.
    pub file: PathBuf,
    /// The AppImage it came from.
    pub image: Option<PathBuf>,
    /// The folders of `$PATH`.
    pub search: Vec<PathBuf>,
}

impl Program {
    /// The one that is running.
    pub fn running() -> io::Result<Self> {
        let file = sys::program::at_its_path(env::current_exe()?);
        let get = |name| env::var_os(name).map(PathBuf::from);
        // A program started from an AppImage inherits both, so this one has to be on the mount.
        let image = get("APPDIR")
            .filter(|mount| mount.is_absolute() && file.starts_with(mount))
            .and_then(|_| get("APPIMAGE"))
            .filter(|image| image.is_absolute());
        let search = env::var_os("PATH").unwrap_or_default();
        Ok(Self {
            file,
            image,
            search: env::split_paths(&search).collect(),
        })
    }

    /// What starts it, now and later.
    pub fn starts(&self) -> &Path {
        self.image.as_deref().unwrap_or(&self.file)
    }
}

/// Whether two paths lead to the same file.
pub(crate) fn is_same(a: &Path, b: &Path) -> bool {
    let real = |path| fs::canonicalize(path).ok();
    real(a).is_some_and(|a| Some(a) == real(b))
}
