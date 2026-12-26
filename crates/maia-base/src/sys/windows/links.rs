//! Links of the disk: symbolic ones, and junctions, which lead to a folder of this computer and
//! may be made by anybody.

use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::fs::{FileTypeExt, OpenOptionsExt, symlink_dir, symlink_file};
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_WRITE_ATTRIBUTES, MAXIMUM_REPARSE_DATA_BUFFER_SIZE,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{FSCTL_GET_REPARSE_POINT, FSCTL_SET_REPARSE_POINT};
use windows::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;

use super::wide;

/// Makes `to` the link that is at `from`. Nothing may be there.
pub(super) fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let data = read(from)?;
    let tag = data.first_chunk().map(|tag| u32::from_le_bytes(*tag));
    if tag != Some(IO_REPARSE_TAG_MOUNT_POINT) {
        let target = fs::read_link(from)?;
        return if fs::symlink_metadata(from)?.file_type().is_symlink_dir() {
            symlink_dir(target, to)
        } else {
            symlink_file(target, to)
        };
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

/// Makes `at` a junction to the folder `to`, for tests.
#[cfg(test)]
pub(crate) fn lead(at: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let shown = wide::plain(to);
    let shown: Vec<u16> = shown.as_os_str().encode_wide().collect();
    let real: Vec<u16> = r"\??\"
        .encode_utf16()
        .chain(shown.iter().copied())
        .collect();
    // Where each begins and how long it is, in bytes; a nul follows both.
    let (one, two) = (real.len() as u16 * 2, shown.len() as u16 * 2);
    let head = [0, one, one + 2, two].into_iter();
    let names = real.into_iter().chain([0]).chain(shown).chain([0]);
    let body: Vec<u8> = head.chain(names).flat_map(u16::to_le_bytes).collect();
    let mut data = IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
    data.extend((body.len() as u32).to_le_bytes());
    data.extend(body);
    fs::create_dir(at)?;
    write(at, &data)
}
