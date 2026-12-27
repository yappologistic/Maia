//! Signals to the process. A request to end (logout, shutdown, `kill`) closes the window the
//! normal way, so the session is saved; if that takes too long, or a second one comes, the
//! process ends anyway. A crash leaves a line in `crash.log` before the usual core dump.

use std::ffi::CString;
use std::io::Read;
use std::os::fd::{AsRawFd, IntoRawFd};
use std::os::unix::ffi::OsStringExt;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::time::Duration;

use super::super::log;
use super::super::system::errno;

/// How long the window may take to close before the process ends without it.
const GRACE: Duration = Duration::from_secs(3);

/// The write end of the pipe that wakes the waiting thread; -1 before `install`.
static WAKE: AtomicI32 = AtomicI32::new(-1);
static ASKED: AtomicU32 = AtomicU32::new(0);
static LOG: OnceLock<CString> = OnceLock::new();

extern "C" fn on_quit(signal: libc::c_int) {
    if ASKED.fetch_add(1, Ordering::Relaxed) > 0 {
        // SAFETY: `_exit` is async-signal-safe and does not return.
        unsafe { libc::_exit(128 + signal) };
    }
    let number = signal as u8;
    let pipe = WAKE.load(Ordering::Relaxed);
    // SAFETY: `write` is async-signal-safe, the byte is a live local, and a descriptor that is
    // not open only makes it fail. `errno` is put back for whatever was interrupted.
    unsafe {
        let errno = errno();
        let before = *errno;
        libc::write(pipe, (&raw const number).cast(), 1);
        *errno = before;
    }
}

/// Only opens, writes and closes, as nothing here may allocate.
extern "C" fn on_crash(signal: libc::c_int) {
    if let Some(path) = LOG.get() {
        // SAFETY: `time` with a null pointer only returns a number.
        let now = unsafe { libc::time(std::ptr::null_mut()) }.max(0) as u64;
        let line = log::Line::new(now, "fatal signal", signal as u64);
        let text = line.bytes();
        // SAFETY: all three calls are async-signal-safe; the path ends in a nul and lives as
        // long as the process, and the lengths are those of the slices.
        unsafe {
            let flags = libc::O_WRONLY | libc::O_APPEND | libc::O_CREAT | libc::O_CLOEXEC;
            let file = libc::open(path.as_ptr(), flags, 0o600);
            if file >= 0 {
                libc::write(file, text.as_ptr().cast(), text.len());
                libc::close(file);
            }
        }
    }
    // SAFETY: SA_RESETHAND put the default action back, so this ends the process as the crash
    // would have, core dump and all.
    unsafe { libc::raise(signal) };
}

fn handle(signal: libc::c_int, handler: extern "C" fn(libc::c_int), flags: libc::c_int) {
    // SAFETY: a zeroed `sigaction` is valid (no flags, default action); the handler has the
    // signature the flags ask for and only makes async-signal-safe calls.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = handler as *const () as usize;
        action.sa_flags = flags;
        libc::sigemptyset(&raw mut action.sa_mask);
        libc::sigaction(signal, &raw const action, std::ptr::null_mut());
    }
}

/// Watches for signals from now on. `quit` runs once, on a thread of its own, at the first
/// request to end.
pub fn install(quit: impl Fn() + Send + 'static) {
    let _ = std::fs::create_dir_all(crate::paths::state_dir());
    if let Ok(path) = CString::new(log::path().into_os_string().into_vec()) {
        let _ = LOG.set(path);
    }
    if let Ok((mut read, write)) = crate::tool::pipe() {
        // The handler needs it for as long as the process lives, so it is never closed.
        WAKE.store(write.as_raw_fd(), Ordering::Relaxed);
        let _ = write.into_raw_fd();
        crate::work::start("signals", move || {
            let mut signal = [0_u8; 1];
            if read.read_exact(&mut signal).is_err() {
                return;
            }
            quit();
            std::thread::sleep(GRACE);
            crate::tool::leave();
            std::process::exit(128 + i32::from(signal[0]));
        });
        for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
            handle(signal, on_quit, libc::SA_RESTART);
        }
    }
    for signal in [
        libc::SIGSEGV,
        libc::SIGILL,
        libc::SIGBUS,
        libc::SIGFPE,
        libc::SIGABRT,
    ] {
        handle(
            signal,
            on_crash,
            libc::SA_RESETHAND | libc::SA_NODEFER | libc::SA_ONSTACK,
        );
    }
}
