//! Being asked to end, and crashing. The console and the end of a session ask; the first closes
//! the window the normal way, so the session is saved, and if that takes too long the process
//! ends anyway. A crash leaves a line in `crash.log`.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_APPEND_DATA, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_ALWAYS, WriteFile,
};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::Diagnostics::Debug::{
    EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, SEM_FAILCRITICALERRORS, SetErrorMode,
    SetUnhandledExceptionFilter,
};
use windows::core::{BOOL, HSTRING};

use super::super::log;
use super::wide;

/// How long the window may take to close before the process ends without it.
const GRACE: Duration = Duration::from_secs(3);

static ASKED: AtomicBool = AtomicBool::new(false);
static QUIT: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static LOG: OnceLock<HSTRING> = OnceLock::new();

/// Runs on a thread that the system makes for it, so it may do anything. The process ends when it
/// returns `false`, and also when it takes too long after the console was closed.
unsafe extern "system" fn on_quit(_what: u32) -> BOOL {
    if ASKED.swap(true, Ordering::Relaxed) {
        return false.into();
    }
    if let Some(quit) = QUIT.get() {
        quit();
        std::thread::sleep(GRACE);
        crate::tool::leave();
    }
    false.into()
}

/// Opens, writes and closes with calls of the system alone: the program cannot be trusted any more.
unsafe extern "system" fn on_crash(about: *const EXCEPTION_POINTERS) -> i32 {
    let Some(path) = LOG.get() else {
        return EXCEPTION_CONTINUE_SEARCH;
    };
    // SAFETY: the system gives pointers that are valid during this call, or null.
    let code = unsafe {
        about
            .as_ref()
            .and_then(|about| about.ExceptionRecord.as_ref())
    }
    .map_or(0, |record| record.ExceptionCode.0 as u32);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |since| since.as_secs());
    let line = log::Line::new(now, "fatal exception", code.into());
    // SAFETY: the path ends in a nul and lives as long as the process, the handle is used only
    // when it is one, and the bytes live through the call.
    unsafe {
        let file = CreateFileW(
            wide::pointer(path),
            FILE_APPEND_DATA.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            None,
        );
        if let Ok(file) = file {
            let _ = WriteFile(file, Some(line.bytes()), None, None);
            let _ = CloseHandle(file);
        }
    }
    EXCEPTION_CONTINUE_SEARCH
}

/// Watches for requests to end and for crashes from now on. `quit` runs once, on a thread of its
/// own, at the first request.
pub fn install(quit: impl Fn() + Send + Sync + 'static) {
    let _ = std::fs::create_dir_all(crate::paths::state_dir());
    if let Ok(path) = wide::path(&log::path()) {
        let _ = LOG.set(path);
    }
    let _ = QUIT.set(Box::new(quit));
    // SAFETY: both functions have the signature that is asked for and live as long as the process.
    unsafe {
        // Without a console there is nobody to ask, which is no error.
        let _ = SetConsoleCtrlHandler(Some(on_quit), true);
        SetUnhandledExceptionFilter(Some(on_crash));
        // A drive with nothing in it is an error for whoever asked, not a box of the system that
        // waits for an answer.
        SetErrorMode(SEM_FAILCRITICALERRORS);
    }
}
