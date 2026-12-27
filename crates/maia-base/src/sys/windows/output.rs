use std::fs::File;
use std::io;
use std::os::windows::io::{AsHandle, AsRawHandle};

use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

use super::wide;

pub(crate) fn take() -> io::Result<File> {
    let output = io::stdout();
    // What was duplicated is inherited by nobody.
    let ours = output.as_handle().try_clone_to_owned()?;
    let handle = HANDLE(output.as_raw_handle());
    // SAFETY: it is the output of this process, which stays open for as long as that runs.
    unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) }
        .map_err(|error| wide::error(&error))?;
    Ok(ours.into())
}

pub(crate) fn show() {
    // One that was given to it, a file or a pipe, is the one that is meant.
    if !io::stdout().as_raw_handle().is_null() {
        return;
    }
    // SAFETY: it takes nothing of ours. Started from anywhere but a console it fails, and then
    // nobody is there to read.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}
