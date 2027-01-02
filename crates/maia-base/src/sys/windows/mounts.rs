//! The drives, by their letters. A disk in a folder is a link to it here, and whoever deletes a
//! folder takes links for what they are.

use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
    STORAGE_PROPERTY_QUERY, StorageDeviceSeekPenaltyProperty,
};
use windows::Win32::System::WindowsProgramming::{
    DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOTE, DRIVE_REMOVABLE,
};

use super::wide;
use crate::mounts::Mount;

pub(crate) fn all() -> Vec<Mount> {
    // SAFETY: the call takes nothing.
    let letters = unsafe { GetLogicalDrives() };
    let letters = (b'A'..=b'Z')
        .enumerate()
        .filter(|(at, _)| letters >> at & 1 != 0);
    letters
        .filter_map(|(_, letter)| mount(&format!("{}:", char::from(letter))))
        .collect()
}

fn mount(device: &str) -> Option<Mount> {
    let path = PathBuf::from(format!(r"{device}\"));
    let text = wide::text(path.as_os_str()).ok()?;
    // SAFETY: the text ends in a nul and lives through the call. This asks no disk.
    let kind = unsafe { GetDriveTypeW(&text) };
    let is_disk = [DRIVE_FIXED, DRIVE_REMOVABLE, DRIVE_CDROM, DRIVE_RAMDISK].contains(&kind);
    let is_remote = kind == DRIVE_REMOTE;
    (is_disk || is_remote).then(|| Mount {
        device: device.to_owned(),
        number: device.to_owned(),
        is_whole: true,
        is_drive: true,
        is_disk,
        is_remote,
        path,
        ..Mount::default()
    })
}

pub(crate) fn look(mount: &mut Mount) {
    let Ok(path) = wide::text(mount.path.as_os_str()) else {
        return;
    };
    // The longest there can be, and the nul.
    let (mut label, mut kind) = ([0; 261], [0; 261]);
    // SAFETY: the path ends in a nul, and all live through the call, which is told how much room
    // there is.
    let asked = unsafe {
        GetVolumeInformationW(&path, Some(&mut label), None, None, None, Some(&mut kind))
    };
    // An empty drive has neither.
    if asked.is_ok() {
        mount.label = written(&label);
        mount.kind = written(&kind);
    }
}

fn written(wide: &[u16]) -> String {
    let end = wide.iter().position(|&letter| letter == 0);
    String::from_utf16_lossy(wide.get(..end.unwrap_or(wide.len())).unwrap_or_default())
}

pub(crate) fn space(path: &Path) -> io::Result<(u64, u64)> {
    // Only folders are answered for.
    let path = path.parent().filter(|_| path.is_file()).unwrap_or(path);
    let path = wide::path(path)?;
    let (mut free, mut all) = (0, 0);
    // SAFETY: the path ends in a nul, and all live through the call.
    unsafe { GetDiskFreeSpaceExW(&path, Some(&raw mut free), Some(&raw mut all), None) }
        .map_err(|error| wide::error(&error))?;
    Ok((all, free))
}

pub(crate) fn turns(mount: &Mount) -> bool {
    // Without a right to the disk itself, which only an administrator has: this needs none.
    let disk = OpenOptions::new()
        .access_mode(0)
        .open(format!(r"\\.\{}", mount.device));
    let Ok(disk) = disk else {
        return false;
    };
    let question = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        ..STORAGE_PROPERTY_QUERY::default()
    };
    let mut answer = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    let mut length = 0;
    // SAFETY: the handle is open through the call, and both sides are told how long they are.
    let asked = unsafe {
        DeviceIoControl(
            HANDLE(disk.as_raw_handle()),
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const question).cast()),
            size_of_val(&question) as u32,
            Some((&raw mut answer).cast()),
            size_of_val(&answer) as u32,
            Some(&raw mut length),
            None,
        )
    };
    asked.is_ok() && answer.IncursSeekPenalty != 0
}

/// Nothing is said of what could be cleared away.
pub(crate) fn clearable(_: &Path) -> Option<u64> {
    None
}
