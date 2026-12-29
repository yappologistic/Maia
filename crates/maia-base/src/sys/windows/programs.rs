//! What runs, what it has open, and ending it.

use std::ffi::{OsString, c_void};
use std::fs::File;
use std::mem::size_of;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::Wdk::Storage::FileSystem::{
    FileProcessIdsUsingFileInformation, NtQueryInformationFile,
};
use windows::Win32::Foundation::{
    FILETIME, HANDLE, HWND, LPARAM, STATUS_INFO_LENGTH_MISMATCH, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Security::{EqualSid, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::Storage::FileSystem::{FILE_READ_ATTRIBUTES, SYNCHRONIZE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::IO::IO_STATUS_BLOCK;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_ACCESS_RIGHTS,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    WM_CLOSE,
};
use windows::core::{BOOL, PWSTR};

use super::folder::itself;

/// A program that runs.
#[derive(Clone, Debug)]
pub struct Program {
    /// When it started, in tenths of microseconds since 1601.
    pub start: u64,
    /// The file it runs from.
    pub path: PathBuf,
    /// Whether it is of the person who runs this one.
    pub is_mine: bool,
}

/// The one numbered `pid`, unless it has ended or may not be asked.
pub fn read(pid: u32) -> Option<Program> {
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE)?;
    let has_ended = ends_within(&process, Duration::ZERO);
    (!has_ended).then_some(Program {
        start: start(&process)?,
        path: path(&process)?,
        is_mine: is_mine(&process),
    })
}

/// The number and the name of each, those that may not be asked too.
pub fn all() -> Vec<(u32, OsString)> {
    let mut all = Vec::new();
    // SAFETY: it makes a list, which the handle owns from here on.
    let Ok(list) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return all;
    };
    // SAFETY: the system just gave us this handle, and nobody else has it.
    let _owned = unsafe { OwnedHandle::from_raw_handle(list.0) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: the list is open and `entry` says how long it is.
    let mut more = unsafe { Process32FirstW(list, &raw mut entry) }.is_ok();
    while more {
        let name = entry.szExeFile.split(|&letter| letter == 0).next();
        let name = OsString::from_wide(name.unwrap_or_default());
        all.push((entry.th32ProcessID, name));
        // SAFETY: as above.
        more = unsafe { Process32NextW(list, &raw mut entry) }.is_ok();
    }
    all
}

/// The numbers of those that have what is at `path` open, this one left out. Only its own disk is
/// asked, and nothing of it is read.
pub fn users(path: &Path) -> Vec<u32> {
    let Ok(file) = itself(path, FILE_READ_ATTRIBUTES.0 | SYNCHRONIZE.0) else {
        return Vec::new();
    };
    // How many there are, then their numbers, each as wide as a pointer.
    let mut room = vec![0_usize; 32];
    while room.len() <= 1 << 16 {
        match list_users(&file, &mut room) {
            Some(true) => {
                let count = room.first().map_or(0, |&count| count as u32 as usize);
                let pids = room.iter().skip(1).take(count).map(|&pid| pid as u32);
                return pids.filter(|&pid| pid != std::process::id()).collect();
            }
            Some(false) => room.resize(room.len() * 4, 0),
            None => break,
        }
    }
    Vec::new()
}

/// False when there was too little room, nothing when the disk does not tell.
fn list_users(file: &File, room: &mut [usize]) -> Option<bool> {
    let mut status = IO_STATUS_BLOCK::default();
    let handle = HANDLE(file.as_raw_handle());
    let length = u32::try_from(size_of_val(room)).ok()?;
    // SAFETY: the file is open, and the answer goes into `room`, whose length is what is given.
    let answer = unsafe {
        NtQueryInformationFile(
            handle,
            &raw mut status,
            room.as_mut_ptr().cast(),
            length,
            FileProcessIdsUsingFileInformation,
        )
    };
    match answer {
        answer if answer.is_ok() => Some(true),
        STATUS_INFO_LENGTH_MISMATCH => Some(false),
        _ => None,
    }
}

/// Asks the program that has this number since `start` to end, as the cross of its window does,
/// or with `force` ends it, and waits as long as `patience` for that. True when it is gone. One
/// without a window cannot be asked.
pub fn end(pid: u32, since: u64, force: bool, patience: Duration) -> bool {
    let mut rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
    if force {
        rights |= PROCESS_TERMINATE;
    }
    // As long as this is open, the number is of this program.
    let Some(process) = open(pid, rights) else {
        return read(pid).is_none_or(|now| now.start != since);
    };
    if start(&process) != Some(since) || ends_within(&process, Duration::ZERO) {
        return true;
    }
    let is_told = if force {
        // SAFETY: the process is open for this.
        unsafe { TerminateProcess(HANDLE(process.as_raw_handle()), 1) }.is_ok()
    } else {
        close_windows(pid)
    };
    is_told && ends_within(&process, patience)
}

fn open(pid: u32, rights: PROCESS_ACCESS_RIGHTS) -> Option<OwnedHandle> {
    // SAFETY: the handle is new, and ours alone from here on.
    unsafe {
        let process = OpenProcess(rights, false, pid).ok()?;
        Some(OwnedHandle::from_raw_handle(process.0))
    }
}

fn ends_within(process: &OwnedHandle, patience: Duration) -> bool {
    let patience = u32::try_from(patience.as_millis()).unwrap_or(u32::MAX - 1);
    // SAFETY: the process is open, for waiting too.
    unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), patience) == WAIT_OBJECT_0 }
}

fn start(process: &OwnedHandle) -> Option<u64> {
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: the process is open, and each time has its place.
    unsafe {
        GetProcessTimes(
            HANDLE(process.as_raw_handle()),
            &raw mut start,
            &raw mut end,
            &raw mut kernel,
            &raw mut user,
        )
    }
    .ok()?;
    Some(u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime))
}

fn path(process: &OwnedHandle) -> Option<PathBuf> {
    let mut path = vec![0_u16; 32_768];
    let mut length = path.len() as u32;
    // SAFETY: the process is open, and the path is written into `path`, whose length is given.
    unsafe {
        QueryFullProcessImageNameW(
            HANDLE(process.as_raw_handle()),
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &raw mut length,
        )
    }
    .ok()?;
    Some(OsString::from_wide(path.get(..length as usize)?).into())
}

fn is_mine(process: &OwnedHandle) -> bool {
    // SAFETY: it only names this process, and is not to be closed.
    let own = unsafe { GetCurrentProcess() };
    let its = user(HANDLE(process.as_raw_handle()));
    let Some((own, its)) = user(own).zip(its) else {
        return false;
    };
    // SAFETY: each is as the system wrote it, with the account it points at in the same memory.
    unsafe {
        let own = (*own.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let its = (*its.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        EqualSid(own, its).is_ok()
    }
}

/// Whose a process is: a `TOKEN_USER` and what it points at.
fn user(process: HANDLE) -> Option<Vec<u64>> {
    let mut token = HANDLE::default();
    // An account is 68 bytes at most, and what points at it 16.
    let mut room = vec![0_u64; 16];
    let mut length = 0;
    // SAFETY: the token is new and ours alone; the answer goes into `room`, whose length in bytes
    // is what is given.
    unsafe {
        OpenProcessToken(process, TOKEN_QUERY, &raw mut token).ok()?;
        let token = OwnedHandle::from_raw_handle(token.0);
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenUser,
            Some(room.as_mut_ptr().cast::<c_void>()),
            size_of_val(&*room) as u32,
            &raw mut length,
        )
        .ok()?;
    }
    Some(room)
}

/// Asks each window of a program to close. False when it has none.
fn close_windows(pid: u32) -> bool {
    struct Asked {
        pid: u32,
        any: bool,
    }

    unsafe extern "system" fn ask(window: HWND, asked: LPARAM) -> BOOL {
        let mut pid = 0;
        // SAFETY: `asked` is the one below, which lives through the call, and nobody else has it.
        // A window that is gone meanwhile is of no program and takes no message.
        unsafe {
            let asked = &mut *(asked.0 as *mut Asked);
            GetWindowThreadProcessId(window, Some(&raw mut pid));
            if pid == asked.pid && IsWindowVisible(window).as_bool() {
                asked.any |= PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok();
            }
        }
        true.into()
    }

    let mut asked = Asked { pid, any: false };
    // SAFETY: the function has the signature that is asked for, and is called only until this
    // returns.
    let _ = unsafe { EnumWindows(Some(ask), LPARAM((&raw mut asked) as isize)) };
    asked.any
}

/// The window of this program that is seen, when it has one.
pub(super) fn own_window() -> Option<HWND> {
    unsafe extern "system" fn ask(window: HWND, found: LPARAM) -> BOOL {
        let mut pid = 0;
        // SAFETY: `found` is the one below, which lives through the call, and nobody else has it.
        // A window that is gone meanwhile is of no program.
        unsafe {
            GetWindowThreadProcessId(window, Some(&raw mut pid));
            let is_it = pid == std::process::id()
                && IsWindowVisible(window).as_bool()
                // A menu or a tip belongs to another window.
                && GetWindow(window, GW_OWNER).is_err();
            if is_it {
                *(found.0 as *mut Option<HWND>) = Some(window);
            }
            (!is_it).into()
        }
    }

    let mut found = None;
    // SAFETY: the function has the signature that is asked for, and is called only until this
    // returns.
    let _ = unsafe { EnumWindows(Some(ask), LPARAM((&raw mut found) as isize)) };
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_program_is_known() {
        let own = std::process::id();
        let it = read(own).unwrap();
        assert!(it.is_mine && it.start > 0);
        assert_eq!(it.path, std::env::current_exe().unwrap());
        let named =
            |(pid, name): &(u32, OsString)| *pid == own && **name == *it.path.file_name().unwrap();
        assert!(all().iter().any(named));
        assert!(read(u32::MAX).is_none());
        assert!(
            end(own, it.start + 1, true, Duration::ZERO),
            "another had its number"
        );
    }
}
