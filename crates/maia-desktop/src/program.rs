//! Which file on the disk this Maia is.

use std::env;
use std::fs;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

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
        let file = without_deleted(env::current_exe()?);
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

/// Once a program was replaced on the disk the kernel calls the running one `<path> (deleted)`;
/// what is at the path now is the new one.
fn without_deleted(file: PathBuf) -> PathBuf {
    let stripped = file.as_os_str().as_bytes().strip_suffix(b" (deleted)");
    let stripped = stripped.map(|bytes| std::ffi::OsString::from_vec(bytes.to_vec()));
    match stripped.map(PathBuf::from) {
        Some(path) if !file.exists() => path,
        _ => file,
    }
}

/// Whether the person can make and replace files in `folder`.
pub(crate) fn is_writable(folder: &Path) -> bool {
    use rustix::fs::{Access, access};
    folder.is_dir() && access(folder, Access::WRITE_OK | Access::EXEC_OK).is_ok()
}

/// Whether two paths lead to the same file.
pub(crate) fn is_same(a: &Path, b: &Path) -> bool {
    let real = |path| fs::canonicalize(path).ok();
    real(a).is_some_and(|a| Some(a) == real(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbus::testing::{folder, put};

    #[test]
    fn a_replaced_program_is_the_one_at_its_path() {
        let at = folder("program");
        let deleted = at.join("maia (deleted)");
        assert_eq!(without_deleted(deleted.clone()), at.join("maia"));
        put(&deleted, "");
        assert_eq!(
            without_deleted(deleted.clone()),
            deleted,
            "it is called that"
        );
        assert!(is_same(&deleted, &at.join(".").join("maia (deleted)")));
        assert!(!is_same(&at.join("none"), &at.join("none")));
        assert!(is_writable(&at) && !is_writable(&deleted) && !is_writable(&at.join("none")));
        let running = Program::running().unwrap();
        assert!(running.starts().is_file());
    }
}
