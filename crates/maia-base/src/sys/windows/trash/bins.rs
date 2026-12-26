//! Where the Recycle Bin of each disk is, and why one does not take something.

use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_DWORD, RegGetValueW,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;
use windows::core::{HSTRING, PWSTR};

use super::super::{disk, wide};
use crate::mounts;

/// The folder in which each disk keeps what this person threw away, on the disks that have one.
pub fn folders() -> Vec<PathBuf> {
    let Some(person) = person() else {
        return Vec::new();
    };
    let bins = mounts::all().into_iter();
    let bins = bins.map(|mount| mount.path.join("$Recycle.Bin").join(&person));
    bins.filter(|bin| bin.is_dir()).collect()
}

/// This person as the system writes them: "S-1-5-21-…".
fn person() -> Option<String> {
    let mut token = HANDLE::default();
    // SAFETY: the handle of this process is always good, and the answer goes to `token` alone.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }.ok()?;
    // Numbers of eight bytes, as what is written begins with an address.
    let mut answer = [0_u64; 32];
    let mut length = 0;
    // SAFETY: the token is open, and no more is written than `answer` has room for.
    let asked = unsafe {
        let at = (&raw mut answer).cast();
        let room = size_of_val(&answer) as u32;
        GetTokenInformation(token, TokenUser, Some(at), room, &raw mut length)
    };
    // SAFETY: it was opened above and is used no more.
    let _ = unsafe { CloseHandle(token) };
    asked.ok()?;
    let mut text = PWSTR::null();
    // SAFETY: the answer holds this, as the call above went well, and lives longer than what it
    // leads to within itself is read. The text is ours to give back, once, after it was read.
    unsafe {
        let user = &*(&raw const answer).cast::<TOKEN_USER>();
        ConvertSidToStringSidW(user.User.Sid, &raw mut text).ok()?;
        let person = text.to_string().ok();
        LocalFree(Some(HLOCAL(text.as_ptr().cast())));
        person
    }
}

/// Why the bin did not take what is at `path`.
pub(super) fn refusal(path: &Path) -> io::Error {
    let none = |text| io::Error::new(io::ErrorKind::Unsupported, text);
    let Some(top) = top(path) else {
        return io::Error::other("the Recycle Bin can't take it");
    };
    // SAFETY: the text lives through the call.
    if unsafe { GetDriveTypeW(wide::pointer(&top)) } != DRIVE_FIXED {
        return none("this disk has no Recycle Bin");
    }
    if is_off(&top) {
        return none("the Recycle Bin of this disk is turned off");
    }
    io::Error::other(
        "the Recycle Bin can't take it: it may be larger than the bin, or its path too long",
    )
}

/// The highest folder of the disk that `path` is on, with its slash.
pub(super) fn top(path: &Path) -> Option<HSTRING> {
    let path = wide::path(path).ok()?;
    let mut top = [0; 1024];
    // SAFETY: the path lives through the call, which knows how much room there is.
    unsafe { GetVolumePathNameW(wide::pointer(&path), &mut top) }.ok()?;
    let end = top.iter().position(|&unit| unit == 0)?;
    let top = disk::from_wide(top.get(..end)?);
    wide::text(wide::plain(&top).as_os_str()).ok()
}

/// Whether things on the disk of `path` are deleted at once.
pub(super) fn is_off_for(path: &Path) -> bool {
    top(path).is_some_and(|top| is_off(&top))
}

/// Whether the person, or whoever runs the computer, has things on this disk deleted at once.
fn is_off(top: &HSTRING) -> bool {
    const POLICIES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    let mut everywhere = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter();
    everywhere.any(|root| is_set(root, POLICIES, "NoRecycleFiles"))
        || settings(top).is_some_and(|key| is_set(HKEY_CURRENT_USER, &key, "NukeOnDelete"))
}

/// Where the person's settings for the bin of the disk with the highest folder `top` are.
pub(super) fn settings(top: &HSTRING) -> Option<String> {
    const VOLUMES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
    let mut name = [0; 64];
    // SAFETY: the text lives through the call, which knows how much room there is.
    unsafe { GetVolumeNameForVolumeMountPointW(wide::pointer(top), &mut name) }.ok()?;
    // "\\?\Volume{…}\", of which the settings have what is in the braces, with them.
    let name = String::from_utf16_lossy(&name);
    let number = name.get(name.find('{')?..=name.find('}')?)?;
    Some(format!(r"{VOLUMES}\{number}"))
}

/// Whether a setting of the system is there and on. Nothing is ever changed there.
fn is_set(root: HKEY, key: &str, name: &str) -> bool {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut value = 0_u32;
    let mut size = size_of::<u32>() as u32;
    let kind: REG_ROUTINE_FLAGS = RRF_RT_REG_DWORD;
    // SAFETY: both texts live through the call, and `size` says how much room `value` has, which
    // takes any number.
    let read = unsafe {
        let at = Some((&raw mut value).cast());
        RegGetValueW(root, &key, &name, kind, None, at, Some(&raw mut size))
    };
    read == ERROR_SUCCESS && value != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_person_and_the_disk_are_known() {
        assert!(person().unwrap().starts_with("S-1-"));
        let top = String::from_utf16_lossy(&top(&std::env::temp_dir()).unwrap());
        assert!(top.ends_with('\\') && !top.starts_with(r"\\"), "{top}");
        assert!(!is_set(
            HKEY_CURRENT_USER,
            r"Software\Maia is not here",
            "Nothing"
        ));
    }
}
