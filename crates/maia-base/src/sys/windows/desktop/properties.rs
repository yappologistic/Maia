//! The dialog "Properties" of Windows, with who may do what and what other programs add to it.
//!
//! It runs their code in the process that opens it, for as long as it is open. That is why a
//! process shows it that does nothing else: one that crashes or hangs takes nothing with it.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, SHCreateShellItemArrayFromIDLists, SHMultiFileProperties, SHOP_FILEPATH,
    SHObjectProperties, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, GetWindowThreadProcessId, IsWindowVisible, MSG,
    MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT, TranslateMessage,
};
use windows::core::BOOL;

use crate::sys::system::apartment::Apartment;
use crate::sys::system::disk::whole;
use crate::sys::system::wide::{error, plain, pointer, text};

/// How long it may take until something is seen.
const PATIENCE: Duration = Duration::from_secs(60);
/// How long nothing may be seen: one dialog can open another as it closes.
const GONE: Duration = Duration::from_secs(1);
/// How often is looked.
const LOOK: u32 = 100;

/// Shows it for `paths`, and is back when the person closed it. For a process of its own.
pub fn properties(paths: &[PathBuf]) -> io::Result<()> {
    let _shell = Apartment::enter();
    match paths {
        [] => return Err(io::ErrorKind::InvalidInput.into()),
        [one] => of_one(one)?,
        many => of_many(many)?,
    }
    let begun = Instant::now();
    let mut seen = None;
    loop {
        pump();
        if is_open() {
            seen = Some(Instant::now());
        }
        match seen {
            Some(last) if last.elapsed() > GONE => return Ok(()),
            None if begun.elapsed() > PATIENCE => return Err(io::ErrorKind::TimedOut.into()),
            _ => {}
        }
        // SAFETY: it waits for nothing but the messages of this thread, for a while.
        unsafe { MsgWaitForMultipleObjects(None, false, LOOK, QS_ALLINPUT) };
    }
}

fn of_one(path: &Path) -> io::Result<()> {
    let path = text(plain(&whole(path)?).as_os_str())?;
    // SAFETY: the text ends in a nul and lives through the call.
    let shown = unsafe { SHObjectProperties(None, SHOP_FILEPATH, pointer(&path), None) };
    if shown.as_bool() {
        Ok(())
    } else {
        Err(io::ErrorKind::NotFound.into())
    }
}

fn of_many(paths: &[PathBuf]) -> io::Result<()> {
    /// Names of things for the shell, given back when they go.
    struct Names(Vec<*const ITEMIDLIST>);
    impl Drop for Names {
        fn drop(&mut self) {
            for name in &self.0 {
                // SAFETY: each was made below, and nobody uses it after this.
                unsafe { CoTaskMemFree(Some(name.cast())) };
            }
        }
    }
    let kind = BHID_DataObject;
    let mut names = Names(Vec::new());
    for path in paths {
        let path = text(plain(&whole(path)?).as_os_str())?;
        let mut name = std::ptr::null_mut();
        // SAFETY: the text lives until the call is back, which sets `name` when it worked.
        unsafe { SHParseDisplayName(pointer(&path), None, &raw mut name, 0, None) }
            .map_err(|why| error(&why))?;
        names.0.push(name);
    }
    // SAFETY: the names live until the end of this function, and the objects count themselves.
    unsafe {
        SHCreateShellItemArrayFromIDLists(&names.0)
            .and_then(|all| all.BindToHandler(None, &raw const kind))
            .and_then(|object: IDataObject| SHMultiFileProperties(&object, 0))
    }
    .map_err(|why| error(&why))
}

/// Hands on what was sent to the windows of this thread.
fn pump() {
    let mut message = MSG::default();
    // SAFETY: the message is a live local, filled in by the first call and only read by the others.
    unsafe {
        while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}

/// Whether a window of this process can be seen.
fn is_open() -> bool {
    extern "system" fn look(window: HWND, found: LPARAM) -> BOOL {
        let mut whose = 0;
        // SAFETY: both only read. `found` is the address of the local below, which is alive for as
        // long as this is called, on its thread alone.
        unsafe {
            GetWindowThreadProcessId(window, Some(&raw mut whose));
            if whose == GetCurrentProcessId() && IsWindowVisible(window).as_bool() {
                *(found.0 as *mut bool) = true;
                return false.into();
            }
        }
        true.into()
    }
    let mut found = false;
    // SAFETY: `look` is called before this is back and gets the address of a live local. That it
    // stopped early is told as an error.
    let _ = unsafe { EnumWindows(Some(look), LPARAM((&raw mut found) as isize)) };
    found
}
