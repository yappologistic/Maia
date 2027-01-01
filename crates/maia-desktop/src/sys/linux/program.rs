//! Files that programs are in.

use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

pub(crate) use crate::sys::unix::program::*;

/// Once a program was replaced on the disk the kernel calls the running one `<path> (deleted)`;
/// what is at the path now is the new one.
pub(crate) fn at_its_path(file: PathBuf) -> PathBuf {
    let stripped = file.as_os_str().as_bytes().strip_suffix(b" (deleted)");
    let stripped = stripped.map(|bytes| OsString::from_vec(bytes.to_vec()));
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

/// Whether the folder at `path` is shown to people as one thing. A desktop here has no such folders.
pub(crate) fn is_package(_: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::Program;
    use crate::testing::{folder, put};

    #[test]
    fn a_replaced_program_is_the_one_at_its_path() {
        let at = folder("program");
        let deleted = at.join("maia (deleted)");
        assert_eq!(at_its_path(deleted.clone()), at.join("maia"));
        put(&deleted, "");
        assert_eq!(at_its_path(deleted.clone()), deleted, "it is called that");
        assert!(is_same(&deleted, &at.join(".").join("maia (deleted)")));
        assert!(!is_same(&at.join("none"), &at.join("none")));
        assert!(is_writable(&at) && !is_writable(&deleted) && !is_writable(&at.join("none")));
        let running = Program::running().unwrap();
        assert!(running.starts().is_file());
    }
}
