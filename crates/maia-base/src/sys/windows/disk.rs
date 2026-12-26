//! Files, where the systems differ.

use std::ffi::OsString;
use std::fs::{File, Metadata, OpenOptions, TryLockError};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_HIDDEN, FILE_FLAG_DELETE_ON_CLOSE, FILE_ID_INFO,
    FileIdInfo, GetFileInformationByHandle, GetFileInformationByHandleEx, MOVEFILE_WRITE_THROUGH,
    MoveFileExW, REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW,
};

use super::wide;

/// Nothing among the files of a folder makes opening wait here.
pub(crate) fn without_waiting(options: &mut OpenOptions) -> &mut OpenOptions {
    options
}

/// A new file has the permissions of its folder, which is how the system gives them.
pub(crate) fn with_rights_of<'a>(
    options: &'a mut OpenOptions,
    _replaced: Option<&Metadata>,
) -> &'a mut OpenOptions {
    options
}

/// The person's own folders are for the person only already, and what is in them takes that over.
pub(crate) fn private_folder(path: &Path) -> io::Result<()> {
    std::fs::create_dir_all(path)
}

/// What tells one writing of a file from the next, besides its length.
pub(crate) fn stamp(about: &Metadata) -> (u64, u64, i64, i64) {
    let written = i64::try_from(about.last_write_time()).unwrap_or(i64::MAX);
    (about.creation_time(), about.file_size(), written, 0)
}

/// Locks `folder` for this process, or says that another one has it. Folders have no locks here,
/// so it is a hidden file in it, which the system takes away with whoever made it.
pub(crate) fn lock_folder(folder: &Path) -> Result<File, TryLockError> {
    let made = OpenOptions::new()
        .write(true)
        .create(true)
        .share_mode(0)
        .attributes(FILE_ATTRIBUTE_HIDDEN.0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
        .open(folder.join(".turn"));
    made.map_err(|error| {
        // The second is said of one that is just going away.
        let taken = [ERROR_SHARING_VIOLATION.0, ERROR_ACCESS_DENIED.0];
        let taken = taken.map(|code| code as i32);
        match error.raw_os_error() {
            Some(code) if taken.contains(&code) => TryLockError::WouldBlock,
            _ => TryLockError::Error(error),
        }
    })
}

pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (wide::path(from)?, wide::path(to)?);
    // SAFETY: both texts end in a nul and live through the call. Without the flag that says so
    // nothing is written over, and nothing is copied to another disk.
    unsafe { MoveFileExW(&from, &to, MOVEFILE_WRITE_THROUGH) }.map_err(|error| wide::error(&error))
}

/// The system has no step that swaps two files.
pub(crate) fn swap(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub(crate) fn real(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize().map(|path| wide::plain(&path))
}

/// The system has a call for exactly this. It moves over all that is not the content: rights,
/// attributes, streams and the time the file was made.
pub(crate) fn take_place(new: &Path, old: &Path, aside: &Path) -> io::Result<()> {
    if std::fs::symlink_metadata(aside).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let (new_name, old_name, aside_name) = (wide::path(new)?, wide::path(old)?, wide::path(aside)?);
    let flags = REPLACEFILE_IGNORE_MERGE_ERRORS;
    // SAFETY: the texts end in a nul and live through the call; what is reserved is left out.
    let replaced = unsafe {
        ReplaceFileW(
            &old_name,
            &new_name,
            wide::pointer(&aside_name),
            flags,
            None,
            None,
        )
    };
    let Err(error) = replaced else { return Ok(()) };
    let error = wide::error(&error);
    // It may stop half way, with the old one at its other name.
    if std::fs::symlink_metadata(old).is_err() && std::fs::symlink_metadata(aside).is_ok() {
        rename_new(aside, old)?;
    }
    Err(error)
}

/// The disk of a file, and its number there.
pub(crate) fn identity(file: &File) -> io::Result<(u64, u128)> {
    let mut id = FILE_ID_INFO::default();
    // SAFETY: the handle is open as long as the file, and the system writes no more than the size
    // it is given, which is that of the structure this information has.
    let known = unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileIdInfo,
            (&raw mut id).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if known.is_ok() {
        let number = u128::from_le_bytes(id.FileId.Identifier);
        return Ok((id.VolumeSerialNumber, number));
    }
    // Disks other than its own, such as sticks and shares, have only the shorter one.
    let about = about(file)?;
    let number = u128::from(about.nFileIndexHigh) << 32 | u128::from(about.nFileIndexLow);
    Ok((about.dwVolumeSerialNumber.into(), number))
}

pub(crate) fn names_of(file: &File) -> io::Result<u64> {
    about(file).map(|about| about.nNumberOfLinks.into())
}

fn about(file: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut about = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open as long as the file, and the structure is ours to write to.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &raw mut about) }
        .map_err(|error| wide::error(&error))?;
    Ok(about)
}

pub(crate) fn read_at(file: &File, into: &mut [u8], at: u64) -> io::Result<usize> {
    file.seek_read(into, at)
}

/// The name that these bytes are, as [`std::ffi::OsStr::as_encoded_bytes`] gave them: UTF-8 with
/// the halves of letters that the system lets stand alone. What is neither becomes `�`.
pub(crate) fn name(bytes: Vec<u8>) -> OsString {
    let mut bytes = match String::from_utf8(bytes) {
        Ok(text) => return text.into(),
        Err(error) => error.into_bytes(),
    };
    let mut wide = Vec::with_capacity(bytes.len());
    while !bytes.is_empty() {
        let good = match std::str::from_utf8(&bytes) {
            Ok(all) => all.len(),
            Err(error) => error.valid_up_to(),
        };
        let bad = bytes.split_off(good);
        wide.extend(String::from_utf8_lossy(&bytes).encode_utf16());
        let used = match bad.as_slice() {
            [] => 0,
            [0xed, high @ 0xa0..=0xbf, low @ 0x80..=0xbf, ..] => {
                wide.push(0xd000 | u16::from(high & 0x3f) << 6 | u16::from(low & 0x3f));
                3
            }
            _ => {
                wide.push(0xfffd);
                1
            }
        };
        bytes = bad.get(used..).unwrap_or_default().to_vec();
    }
    OsString::from_wide(&wide)
}

/// Whether the file at `path` is a program. Scripts are not: the system hands them to a shell,
/// which takes their arguments apart in its own way.
pub(crate) fn is_program(path: &Path) -> bool {
    path.extension()
        .is_some_and(|kind| kind.eq_ignore_ascii_case("exe") || kind.eq_ignore_ascii_case("com"))
        && std::fs::metadata(path).is_ok_and(|about| about.is_file())
}

/// What stays as it is in the path of an address, besides letters and digits. Only the letter of
/// a drive is followed by a colon.
pub(crate) const PLAIN: &[u8] = b"/-_.~:";

/// The host and path of the `file://` address of an absolute path.
pub(crate) fn address(path: &Path) -> (String, Vec<u8>) {
    let path = wide::plain(path);
    let mut host = String::new();
    let mut out = Vec::new();
    for part in path.components() {
        match part {
            Component::Prefix(prefix) => {
                out.push(b'/');
                if let Prefix::UNC(server, share) = prefix.kind() {
                    host = server.to_string_lossy().into_owned();
                    out.extend(share.as_encoded_bytes());
                } else {
                    out.extend(prefix.as_os_str().as_encoded_bytes());
                }
            }
            Component::RootDir => out.push(b'/'),
            other => {
                if out.last() != Some(&b'/') {
                    out.push(b'/');
                }
                out.extend(other.as_os_str().as_encoded_bytes());
            }
        }
    }
    (host, out)
}

/// The path that a `file://` address names. One of another host names nothing: only asking for
/// such a path sends that host who the person is.
pub(crate) fn from_address(host: &str, path: Vec<u8>) -> Option<PathBuf> {
    let here = host.is_empty() || host.eq_ignore_ascii_case("localhost");
    let [b'/', drive, b':', ..] = path.as_slice() else {
        return None;
    };
    if !here || !drive.is_ascii_alphabetic() {
        return None;
    }
    let path = path.into_iter().skip(1);
    let path = path
        .map(|byte| if byte == b'/' { b'\\' } else { byte })
        .collect();
    let path = PathBuf::from(name(path));
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_comes_back_from_its_bytes() {
        for wide in [
            &[0x61, 0x62][..],
            &[0xe9, 0x20ac],
            &[0xd83c, 0xdf0a],
            &[0x61, 0xd800, 0x62],
            &[0xdc00],
        ] {
            let there = OsString::from_wide(wide);
            assert_eq!(name(there.as_encoded_bytes().to_vec()), there);
        }
    }

    #[test]
    fn a_real_path_is_written_plainly() {
        let folder = std::env::temp_dir();
        let path = real(&folder.join(".")).unwrap();
        assert!(path.is_absolute() && !path.to_str().unwrap().starts_with(r"\\?\"));
        assert!(real(&folder.join("nothing is called this")).is_err());
    }

    #[test]
    fn addresses_have_drives_and_hosts() {
        let is = |path: &str, host: &str, rest: &str| {
            let (found, bytes) = address(Path::new(path));
            assert_eq!((found.as_str(), bytes.as_slice()), (host, rest.as_bytes()));
        };
        is(r"C:\", "", "/C:/");
        is(r"C:\a b\c", "", "/C:/a b/c");
        is(r"\\?\C:\a", "", "/C:/a");
        is(r"\\server\share\x", "server", "/share/x");
        let from = |host: &str, path: &str| from_address(host, path.into());
        assert_eq!(from("", "/C:/a b"), Some(r"C:\a b".into()));
        assert_eq!(from("localhost", "/c:/"), Some(r"c:\".into()));
        assert_eq!(from("server", "/share/x"), None);
        assert_eq!(from("", "/etc/x"), None);
        assert_eq!(from("", "/C:x"), None);
    }
}
