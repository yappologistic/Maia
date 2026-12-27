//! Links of the disk: symbolic ones, and junctions, which lead to a folder of this computer and
//! may be made by anybody.

use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{FileTypeExt, OpenOptionsExt, symlink_dir, symlink_file};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};

use windows::Win32::Foundation::{ERROR_PRIVILEGE_NOT_HELD, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_WRITE_ATTRIBUTES, MAXIMUM_REPARSE_DATA_BUFFER_SIZE,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{FSCTL_GET_REPARSE_POINT, FSCTL_SET_REPARSE_POINT};
use windows::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;

use super::wide;

/// Makes `at` a link to `target`. Not everybody may make one, but a junction, which leads to a
/// folder of this computer, anybody may.
pub(super) fn new(target: &Path, at: &Path) -> io::Result<()> {
    let real = at.parent().unwrap_or(at).join(target);
    if !real.is_dir() {
        return symlink_file(target, at).map_err(told);
    }
    match symlink_dir(target, at) {
        Err(error) if is_forbidden(&error) => {
            let made = junction_to(&wide::plain(&real.canonicalize()?));
            let made = made.ok_or_else(|| told(error))?;
            fs::create_dir(at)?;
            write(at, &made).inspect_err(|_| {
                let _ = fs::remove_dir(at);
            })
        }
        done => done,
    }
}

fn is_forbidden(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD.0 as i32)
}

/// `error` in words that help.
fn told(error: io::Error) -> io::Error {
    if is_forbidden(&error) {
        io::Error::other(
            "Windows makes links to files and to other computers only when Developer Mode is on, in \
             its settings for developers",
        )
    } else {
        error
    }
}

/// Makes `to` the link that is at `from`. Nothing may be there.
pub(super) fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let data = read(from)?;
    let tag = data.first_chunk().map(|tag| u32::from_le_bytes(*tag));
    if tag != Some(IO_REPARSE_TAG_MOUNT_POINT) {
        let target = fs::read_link(from)?;
        let made = if fs::symlink_metadata(from)?.file_type().is_symlink_dir() {
            symlink_dir(target, to)
        } else {
            symlink_file(target, to)
        };
        return made.map_err(told);
    }
    fs::create_dir(to)?;
    write(to, &data).inspect_err(|_| {
        let _ = fs::remove_dir(to);
    })
}

/// Turns the empty folder at `path` into the link that `data` says.
fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    let link = itself(path, FILE_WRITE_ATTRIBUTES.0)?;
    // SAFETY: the handle is open through the call, which reads `data` and no more of it than
    // there is.
    unsafe {
        DeviceIoControl(
            HANDLE(link.as_raw_handle()),
            FSCTL_SET_REPARSE_POINT,
            Some(data.as_ptr().cast::<c_void>()),
            data.len() as u32,
            None,
            0,
            None,
            None,
        )
    }
    .map_err(|error| wide::error(&error))
}

/// What the disk holds for the link at `path`.
fn read(path: &Path) -> io::Result<Vec<u8>> {
    let link = itself(path, FILE_READ_ATTRIBUTES.0)?;
    let mut data = vec![0; MAXIMUM_REPARSE_DATA_BUFFER_SIZE as usize];
    let mut length = 0;
    // SAFETY: the handle is open through the call, which is told how much room there is.
    unsafe {
        DeviceIoControl(
            HANDLE(link.as_raw_handle()),
            FSCTL_GET_REPARSE_POINT,
            None,
            0,
            Some(data.as_mut_ptr().cast::<c_void>()),
            data.len() as u32,
            Some(&raw mut length),
            None,
        )
    }
    .map_err(|error| wide::error(&error))?;
    data.truncate(length as usize);
    Ok(data)
}

/// Opens what is at `path` itself for `rights`.
fn itself(path: &Path, rights: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(rights)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path)
}

/// What the disk holds for a junction to the folder `to`. `None` for one on another computer, where
/// it would lead nowhere.
fn junction_to(to: &Path) -> Option<Vec<u8>> {
    let Some(Component::Prefix(start)) = to.components().next() else {
        return None;
    };
    if !matches!(start.kind(), Prefix::Disk(_)) {
        return None;
    }
    let shown: Vec<u16> = to.as_os_str().encode_wide().collect();
    let start = r"\??\".encode_utf16();
    let real: Vec<u16> = start.chain(shown.iter().copied()).collect();
    // Where each begins and how long it is, in bytes; a nul follows both.
    let (one, two) = (real.len() as u16 * 2, shown.len() as u16 * 2);
    let head = [0, one, one + 2, two].into_iter();
    let names = real.into_iter().chain([0]).chain(shown).chain([0]);
    let body: Vec<u8> = head.chain(names).flat_map(u16::to_le_bytes).collect();
    let mut data = IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
    data.extend((body.len() as u32).to_le_bytes());
    data.extend(body);
    Some(data)
}

/// Makes `at` a junction to the folder `to`, for tests.
#[cfg(test)]
pub(crate) fn lead(at: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(at)?;
    write(at, &junction_to(&wide::plain(to)).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_junction_leads_to_a_folder_of_this_computer_only() {
        assert!(junction_to(Path::new(r"C:\x")).is_some());
        assert!(junction_to(Path::new(r"\\server\share\x")).is_none());
    }
}
