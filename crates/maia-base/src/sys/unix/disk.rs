//! Files, where the systems differ.

use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, File, FileType, Metadata, OpenOptions, Permissions, TryLockError};
use std::io;
use std::os::fd::AsFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{
    DirBuilderExt, FileExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt,
};
use std::path::{Path, PathBuf};

use rustix::fs::{Access, CWD, RenameFlags, access, renameat, renameat_with, statat};
use rustix::io::Errno;

use super::super::system::attributes;
pub(crate) use super::super::system::copying::from_the_disk;
use super::super::system::folder::LOOK;
use crate::files::Attributes;
use crate::names::Unfit;

/// Opens the file at `path`, and does not wait for somebody to write to it when it is a named pipe.
pub(crate) fn open(options: &mut OpenOptions, path: &Path) -> io::Result<File> {
    let flags = libc::O_NONBLOCK | libc::O_CLOEXEC;
    options.custom_flags(flags).open(path)
}

/// Has a new file take the permissions of the one it replaces; without one it is for its owner only.
pub(crate) fn with_rights_of<'a>(
    options: &'a mut OpenOptions,
    replaced: Option<&Metadata>,
) -> &'a mut OpenOptions {
    options.mode(replaced.map_or(0o600, |about| about.permissions().mode() & 0o777))
}

pub(crate) fn private_folder(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

/// What tells one writing of a file from the next, besides its length and time.
pub(crate) fn stamp(about: &Metadata) -> (u64, u64, i64, i64) {
    (about.ino(), about.len(), about.mtime(), about.mtime_nsec())
}

/// Locks `folder` for this process, or says that another one has it.
pub(crate) fn lock_folder(folder: &Path) -> Result<File, TryLockError> {
    let folder = File::open(folder).map_err(TryLockError::Error)?;
    folder.try_lock().map(|()| folder)
}

/// Whether the file system does not know how to do what was asked. macOS has two numbers for that,
/// which are one and the same on Linux.
pub(crate) fn is_beyond(error: Errno) -> bool {
    error == Errno::INVAL || io::Error::from(error).kind() == io::ErrorKind::Unsupported
}

pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    rename_new_at(CWD, from, CWD, to)
}

/// Moves `from`, as seen from the folder `at`, to `to` as seen from `there`, if nothing is there.
/// The kernel looks and moves in one step; a file system that cannot gets the look, then the move.
pub(crate) fn rename_new_at(
    at: impl AsFd,
    from: &Path,
    there: impl AsFd,
    to: &Path,
) -> io::Result<()> {
    match renameat_with(&at, from, &there, to, RenameFlags::NOREPLACE) {
        Err(error) if is_beyond(error) => look_and_rename(at, from, there, to),
        other => Ok(other?),
    }
}

fn look_and_rename(at: impl AsFd, from: &Path, there: impl AsFd, to: &Path) -> io::Result<()> {
    // What cannot be told counts as taken.
    if !matches!(statat(&there, to, LOOK), Err(Errno::NOENT)) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    // Asked again without the condition, so that a real "invalid", such as a folder moved into
    // itself, is still said.
    Ok(renameat(at, from, there, to)?)
}

pub(crate) fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

pub(crate) fn swap(a: &Path, b: &Path) -> io::Result<()> {
    Ok(renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE)?)
}

pub(crate) fn whole(path: &Path) -> io::Result<PathBuf> {
    std::path::absolute(path)
}

/// `path` for the calls of the standard library, which find what has this very name by it.
#[expect(clippy::unnecessary_wraps, reason = "Windows has names that need more")]
pub(crate) fn itself(path: &Path) -> io::Result<PathBuf> {
    Ok(path.to_path_buf())
}

pub(crate) fn real(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize()
}

/// Swaps the two where the file system can, so that there is a file at `old` at every moment.
pub(crate) fn take_place(new: &Path, old: &Path, aside: &Path) -> io::Result<()> {
    if swap(new, old).is_ok() {
        return rename_new(new, aside).inspect_err(|_| {
            let _ = swap(new, old);
        });
    }
    rename_new(old, aside)?;
    // Somebody may have put a file there meanwhile, which is not ours to write over.
    rename_new(new, old).inspect_err(|_| {
        // What went wrong first is said. When this does too, the old one keeps the other name.
        let _ = rename_new(aside, old);
    })
}

pub(crate) fn read_at(file: &File, into: &mut [u8], at: u64) -> io::Result<usize> {
    FileExt::read_at(file, into, at)
}

/// The name that these bytes are. Every one is a name here.
pub(crate) fn name(bytes: Vec<u8>) -> OsString {
    OsString::from_vec(bytes)
}

/// The same, as they are.
#[expect(
    clippy::unnecessary_wraps,
    reason = "not all bytes are names on other systems"
)]
pub(crate) fn borrowed(bytes: &[u8]) -> Option<&OsStr> {
    Some(OsStr::from_bytes(bytes))
}

pub(crate) fn unfit(name: &OsStr) -> Option<Unfit> {
    let bytes = name.as_encoded_bytes();
    let stands = bytes.iter().find(|byte| matches!(byte, b'/' | 0));
    if let Some(&stands) = stands {
        return Some(Unfit::Letter(stands.into()));
    }
    (bytes.len() > 255).then_some(Unfit::Length)
}

/// Whether this person may write to the file at `path`, or make files in the folder there.
pub(crate) fn may_write(path: &Path) -> bool {
    access(path, Access::WRITE_OK).is_ok()
}

pub(crate) fn new_private_folder(path: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(path)
}

pub(crate) fn is_ours(about: &Metadata) -> bool {
    about.uid() == rustix::process::getuid().as_raw()
}

pub(crate) fn writable(rights: &Permissions) -> Permissions {
    Permissions::from_mode(rights.mode() | 0o200)
}

pub(crate) fn is_socket(kind: FileType) -> bool {
    kind.is_socket()
}

pub(crate) fn is_in_use(error: &io::Error) -> bool {
    matches!(
        Errno::from_io_error(error),
        Some(Errno::BUSY | Errno::TXTBSY)
    )
}

pub(crate) fn copy_attributes(from: &File, to: &File, which: Attributes) {
    attributes::copy(from.as_fd(), to.as_fd(), which);
}

/// Whether the file at `path` is a program.
pub(crate) fn is_program(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
}

/// What stays as it is in the path of an address, besides letters and digits.
pub(crate) const PLAIN: &[u8] = b"/-_.~";

/// The host and path of the `file://` address of an absolute path.
pub(crate) fn address(path: &Path) -> (String, Vec<u8>) {
    (String::new(), path.as_os_str().as_encoded_bytes().to_vec())
}

/// The path that a `file://` address names. One of another host names nothing here.
pub(crate) fn from_address(host: &str, path: Vec<u8>) -> Option<PathBuf> {
    let here = host.is_empty() || host.eq_ignore_ascii_case("localhost");
    (here && path.first() == Some(&b'/')).then(|| name(path).into())
}

#[cfg(test)]
mod tests {
    use std::ffi::{CString, OsStr};
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::files::{Loaded, free_name, load_json, open_plain, put_over, save_json};

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("maia-disk-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    /// Makes a named pipe.
    fn pipe(at: &Path) {
        let path = CString::new(at.as_os_str().as_bytes()).unwrap();
        // SAFETY: the path ends in a nul and lives through the call.
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    }

    #[test]
    fn both_numbers_of_not_supported_are_known() {
        for error in [Errno::NOTSUP, Errno::OPNOTSUPP, Errno::NOSYS, Errno::INVAL] {
            assert!(is_beyond(error), "{error}");
        }
        for error in [Errno::EXIST, Errno::XDEV, Errno::ACCESS] {
            assert!(!is_beyond(error), "{error}");
        }
    }

    #[test]
    fn a_dangling_link_counts_as_taken() {
        let at = folder("link");
        symlink("nowhere", at.join("x")).unwrap();
        assert_eq!(free_name(&at, OsStr::new("x")), at.join("x (1)"));
        fs::write(at.join("y"), "y").unwrap();
        assert!(rename_new(&at.join("y"), &at.join("x")).is_err());
        assert_eq!(fs::read_to_string(at.join("y")).unwrap(), "y");
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn without_a_step_for_it_only_a_name_that_is_surely_free_is_taken() {
        let at = folder("look");
        fs::write(at.join("a"), "a").unwrap();
        fs::write(at.join("b"), "b").unwrap();
        let moved = |to: &Path| look_and_rename(CWD, &at.join("a"), CWD, &at.join(to));
        // Nothing can be found out about the second.
        for to in ["b", "b/c"] {
            let error = moved(Path::new(to)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists, "{to}");
        }
        assert_eq!(fs::read_to_string(at.join("b")).unwrap(), "b");
        moved(Path::new("c")).unwrap();
        assert_eq!(fs::read_to_string(at.join("c")).unwrap(), "a");
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_written_over() {
        let at = folder("unreadable");
        let path = at.join("settings.json");
        // Whoever may do anything can read every file, but nobody a pipe as one.
        pipe(&path);
        assert!(matches!(load_json::<Vec<u8>>(&path), Loaded::Missing));
        assert!(save_json(&path, &vec![1]).is_err());
        assert!(!fs::metadata(&path).unwrap().is_file());
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn what_does_not_reach_the_disk_replaces_nothing() {
        let at = folder("over");
        let (new, old) = (at.join("new"), at.join("old"));
        fs::write(&old, "old").unwrap();
        // A pipe can be given a name, but not be brought to a disk. macOS says that it was.
        if cfg!(target_os = "linux") {
            pipe(&new);
            assert!(put_over(&new, &old).is_err());
            assert_eq!(fs::read_to_string(&old).unwrap(), "old");
            fs::remove_file(&new).unwrap();
        }
        fs::write(&new, "new").unwrap();
        put_over(&new, &old).unwrap();
        assert_eq!(fs::read_to_string(&old).unwrap(), "new");
        assert!(!new.exists());
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_pipe_is_not_waited_for() {
        let at = folder("pipe");
        let path = at.join("p");
        pipe(&path);
        assert!(open_plain(&path).is_none());
        assert!(open_plain(&at).is_none());
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn settings_kept_elsewhere_are_written_there() {
        let at = folder("linked");
        let real = at.join("dotfiles.json");
        let link = at.join("settings.json");
        fs::write(&real, "[1]").unwrap();
        symlink("dotfiles.json", &link).unwrap();
        save_json(&link, &vec![2]).unwrap();
        assert!(link.is_symlink());
        assert!(matches!(load_json::<Vec<u8>>(&real), Loaded::Read(v) if v == [2]));
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn writing_keeps_permissions_and_leaves_no_part_behind() {
        let at = folder("whole");
        let path = at.join("deep/settings.json");
        save_json(&path, &vec![1, 2]).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
        save_json(&path, &vec![3]).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644
        );
        assert!(matches!(load_json::<Vec<u8>>(&path), Loaded::Read(v) if v == [3]));
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn any_byte_comes_back_from_an_address() {
        // One that is no text cannot be made by every file system, but named in every address.
        let every: Vec<u8> = (1..=255).collect();
        let path = PathBuf::from(name([b"/dir/", every.as_slice()].concat()));
        let uri = crate::uri::from_path(&path);
        assert!(uri.is_ascii() && !uri.contains(' '));
        assert_eq!(crate::uri::to_path(&uri), Some(path));
    }
}
