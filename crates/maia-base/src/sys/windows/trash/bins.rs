//! Where the Recycle Bin of each disk is, and what the person set for it.

use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
    GetVolumePathNamesForVolumeNameW,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_DWORD, RegGetValueW,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;
use windows::core::{HSTRING, PWSTR};

use super::super::{disk, wide};
use crate::mounts::{self, Mount};

/// The person's own settings.
pub(super) const OWN: HKEY = HKEY_CURRENT_USER;

/// The folder in which each disk keeps what this person threw away, on the disks that have one. What
/// another computer has is not theirs to empty from here, and may not answer.
pub fn folders() -> Vec<PathBuf> {
    let Some(person) = person() else {
        return Vec::new();
    };
    let bins = on_disks(mounts::all(), &person);
    bins.filter(|bin| bin.is_dir()).collect()
}

/// Where the bins of `person` are on those of `mounts` that this computer has itself.
fn on_disks(mounts: Vec<Mount>, person: &str) -> impl Iterator<Item = PathBuf> {
    let own = mounts.into_iter().filter(|mount| !mount.is_remote);
    own.map(move |mount| mount.path.join("$Recycle.Bin").join(person))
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

/// An error of kind `Unsupported` when the disk of `path` has no bin that is in use.
pub(super) fn is_in_use(path: &Path) -> io::Result<()> {
    let none = |text| Err(io::Error::new(io::ErrorKind::Unsupported, text));
    let top = top(path).ok_or(io::ErrorKind::NotFound)?;
    // SAFETY: the text lives through the call.
    if unsafe { GetDriveTypeW(wide::pointer(&top)) } != DRIVE_FIXED {
        return none("this disk has no Recycle Bin");
    }
    if is_off(&top) {
        return none("the Recycle Bin of this disk is turned off");
    }
    Ok(())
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

/// Whether `path` is on the disk of `bin`, by the letter and the folders which that has now. The path
/// may come from a stranger, and Windows would sign in at another computer to look for it. So it is
/// told by the text alone.
pub(super) fn is_beside(bin: &Path, path: &Path) -> bool {
    let path = wide::plain(path);
    let is_below = |top: &PathBuf| {
        let mut parts = path.components();
        top.components().all(|above| {
            let part = parts.next();
            part.is_some_and(|it| it.as_os_str().eq_ignore_ascii_case(above.as_os_str()))
        })
    };
    mounted_at(bin).iter().any(is_below)
}

/// The letter of the disk of `path`, and the folders that show it.
fn mounted_at(path: &Path) -> Vec<PathBuf> {
    let Some(disk) = top(path).and_then(|top| named(&top)) else {
        return Vec::new();
    };
    let disk = HSTRING::from(disk);
    let mut length = 0;
    // SAFETY: the name lives through both calls. The first only says how much room is needed, and the
    // second knows how much there is.
    let tops = unsafe {
        let _ = GetVolumePathNamesForVolumeNameW(&disk, None, &raw mut length);
        let mut tops = vec![0; length as usize];
        GetVolumePathNamesForVolumeNameW(&disk, Some(&mut tops), &raw mut length).map(|()| tops)
    };
    let tops = tops.unwrap_or_default();
    // Each ends in a nul, and one more comes after the last.
    let each = tops.split(|&unit| unit == 0).filter(|top| !top.is_empty());
    each.map(disk::from_wide).collect()
}

/// The name that Windows gave the disk with the highest folder `top`, which stays when its letter
/// changes.
fn named(top: &HSTRING) -> Option<String> {
    let mut name = [0; 64];
    // SAFETY: the text lives through the call, which knows how much room there is.
    unsafe { GetVolumeNameForVolumeMountPointW(wide::pointer(top), &mut name) }.ok()?;
    let end = name.iter().position(|&unit| unit == 0)?;
    Some(String::from_utf16_lossy(name.get(..end)?))
}

/// Whether the person, or whoever runs the computer, has things on this disk deleted at once.
fn is_off(top: &HSTRING) -> bool {
    let is_set = |number: Option<u32>| number.is_some_and(|number| number != 0);
    let own = settings(top).and_then(|key| number(OWN, &key, "NukeOnDelete"));
    is_set(rule("NoRecycleFiles")) || is_set(own)
}

/// What a rule of whoever runs the computer says, for this person or for everybody.
pub(super) fn rule(name: &str) -> Option<u32> {
    const RULES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    let of = |root| number(root, RULES, name);
    of(HKEY_LOCAL_MACHINE).or_else(|| of(HKEY_CURRENT_USER))
}

/// Where the person's settings for the bin of the disk with the highest folder `top` are.
pub(super) fn settings(top: &HSTRING) -> Option<String> {
    const VOLUMES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
    let name = named(top)?;
    // "\\?\Volume{…}\", of which the settings have what is in the braces, with them.
    let number = name.get(name.find('{')?..=name.find('}')?)?;
    Some(format!(r"{VOLUMES}\{number}"))
}

/// A number among the settings of the system. Nothing is ever changed there.
pub(super) fn number(root: HKEY, key: &str, name: &str) -> Option<u32> {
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
    (read == ERROR_SUCCESS).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_of_another_computer_has_no_bin_here() {
        let mount = |letter: &str, is_remote| Mount {
            path: letter.into(),
            is_remote,
            ..Mount::default()
        };
        let all = vec![mount(r"P:\", false), mount(r"Q:\", true)];
        let bins: Vec<_> = on_disks(all, "S-1").collect();
        assert_eq!(bins, [PathBuf::from(r"P:\$Recycle.Bin\S-1")]);
    }

    /// The address is one that is kept for documentation: nothing is there, and to look would take
    /// many seconds.
    #[test]
    fn what_was_beside_a_bin_is_known_without_a_look() {
        let here = wide::plain(&std::env::temp_dir().canonicalize().unwrap());
        let top = here.ancestors().last().unwrap();
        let bin = top.join(r"$Recycle.Bin\S-1");
        let began = std::time::Instant::now();
        for near in [
            here.clone(),
            here.to_string_lossy().to_lowercase().into(),
            wide::whole(&here).unwrap(),
            top.join(r"not\there.txt"),
        ] {
            assert!(is_beside(&bin, &near), "{}", near.display());
        }
        for far in [
            r"\\192.0.2.1\share\a.txt",
            r"\\?\UNC\192.0.2.1\share\a.txt",
            "1:\\a.txt",
            "",
        ] {
            assert!(!is_beside(&bin, Path::new(far)), "{far}");
        }
        assert!(began.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn the_person_and_the_disk_are_known() {
        assert!(person().unwrap().starts_with("S-1-"));
        let top = String::from_utf16_lossy(&top(&std::env::temp_dir()).unwrap());
        assert!(top.ends_with('\\') && !top.starts_with(r"\\"), "{top}");
        assert_eq!(number(OWN, r"Software\Maia is not here", "Nothing"), None);
    }
}
